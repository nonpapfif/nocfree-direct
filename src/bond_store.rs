use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer};
use embedded_storage_async::nor_flash::{NorFlash, ReadNorFlash};
use nrf_softdevice::Flash;
use nrf_softdevice::ble::security::SecurityHandler;
use nrf_softdevice::ble::{
    Address, Connection, EncryptionInfo, IdentityKey, MasterId, SecurityMode, gatt_server,
};
use nrf_softdevice::raw;

use crate::bond_record::{
    BondRecord, PAGE_SIZE, RECORD_BYTES, STORAGE_START, SYS_ATTR_CAPACITY, bond_page, decode_bond,
    encode_bond,
};
use crate::dongle_protocol::half_accepts_bond;

#[derive(Clone, Copy)]
struct Peer {
    master_id: MasterId,
    key: EncryptionInfo,
    peer_id: IdentityKey,
    sys_attr_len: u8,
    sys_attrs: [u8; SYS_ATTR_CAPACITY],
}

#[repr(C, align(4))]
struct AlignedRecord([u8; RECORD_BYTES]);

pub struct BondStore<const N: usize> {
    peers: Mutex<CriticalSectionRawMutex, RefCell<[Option<Peer>; N]>>,
    dirty: AtomicU8,
    save_request: Signal<CriticalSectionRawMutex, ()>,
    ready: AtomicBool,
}

impl<const N: usize> Default for BondStore<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> BondStore<N> {
    pub const fn new() -> Self {
        Self {
            peers: Mutex::new(RefCell::new([None; N])),
            dirty: AtomicU8::new(0),
            save_request: Signal::new(),
            ready: AtomicBool::new(false),
        }
    }

    pub async fn wait_ready(&self) {
        while !self.ready.load(Ordering::Acquire) {
            Timer::after(Duration::from_millis(1)).await;
        }
    }

    pub fn has_peer(&self, slot: usize) -> bool {
        self.peer(slot).is_some()
    }

    pub fn matches(&self, slot: usize, address: Address) -> bool {
        self.peer(slot)
            .is_some_and(|peer| peer.peer_id.is_match(address))
    }

    pub fn clear(&self, slot: usize) {
        self.set_peer(slot, None);
        self.request_save(slot);
    }

    fn peer(&self, slot: usize) -> Option<Peer> {
        self.peers.lock(|peers| peers.borrow()[slot])
    }

    fn set_peer(&self, slot: usize, peer: Option<Peer>) {
        self.peers.lock(|peers| peers.borrow_mut()[slot] = peer);
    }

    fn request_save(&self, slot: usize) {
        self.dirty.fetch_or(1 << slot, Ordering::AcqRel);
        self.save_request.signal(());
    }
}

pub struct SlotSecurity<const N: usize> {
    store: &'static BondStore<N>,
    slot: usize,
    open: &'static AtomicBool,
}

impl<const N: usize> SlotSecurity<N> {
    pub const fn new(store: &'static BondStore<N>, slot: usize, open: &'static AtomicBool) -> Self {
        Self { store, slot, open }
    }

    fn occupied_by_other(&self, connection: &Connection) -> bool {
        !self.open.load(Ordering::Acquire)
            && self.store.has_peer(self.slot)
            && !self.store.matches(self.slot, connection.peer_address())
    }
}

impl<const N: usize> SecurityHandler for SlotSecurity<N> {
    fn can_bond(&self, connection: &Connection) -> bool {
        half_accepts_bond(
            self.store.matches(self.slot, connection.peer_address()),
            self.open.load(Ordering::Acquire),
        )
    }

    fn on_security_update(&self, connection: &Connection, security_mode: SecurityMode) {
        if matches!(security_mode, SecurityMode::NoAccess | SecurityMode::Open) {
            return;
        }
        if self.occupied_by_other(connection) {
            let connection = connection.clone();
            let _ = connection.disconnect();
        }
    }

    fn on_bonded(
        &self,
        _connection: &Connection,
        master_id: MasterId,
        key: EncryptionInfo,
        peer_id: IdentityKey,
    ) {
        self.store.set_peer(
            self.slot,
            Some(Peer {
                master_id,
                key,
                peer_id,
                sys_attr_len: 0,
                sys_attrs: [0; SYS_ATTR_CAPACITY],
            }),
        );
        self.open.store(false, Ordering::Release);
        self.store.request_save(self.slot);
    }

    fn get_key(&self, _connection: &Connection, master_id: MasterId) -> Option<EncryptionInfo> {
        self.store
            .peer(self.slot)
            .and_then(|peer| (peer.master_id == master_id).then_some(peer.key))
    }

    fn get_peripheral_key(&self, connection: &Connection) -> Option<(MasterId, EncryptionInfo)> {
        self.store.peer(self.slot).and_then(|peer| {
            peer.peer_id
                .is_match(connection.peer_address())
                .then_some((peer.master_id, peer.key))
        })
    }

    fn save_sys_attrs(&self, connection: &Connection) {
        let Some(stored) = self.store.peer(self.slot) else {
            return;
        };
        if !stored.peer_id.is_match(connection.peer_address()) {
            return;
        }
        let mut peer = stored;
        let Ok(length) = gatt_server::get_sys_attrs(connection, &mut peer.sys_attrs) else {
            return;
        };
        peer.sys_attr_len = length.min(SYS_ATTR_CAPACITY) as u8;
        if peer.sys_attr_len == stored.sys_attr_len && peer.sys_attrs == stored.sys_attrs {
            return;
        }
        self.store.set_peer(self.slot, Some(peer));
        self.store.request_save(self.slot);
    }

    fn load_sys_attrs(&self, connection: &Connection) {
        let peer = self.store.peer(self.slot);
        let attrs = peer.as_ref().and_then(|peer| {
            peer.peer_id
                .is_match(connection.peer_address())
                .then_some(&peer.sys_attrs[..peer.sys_attr_len as usize])
        });
        let _ = gatt_server::set_sys_attrs(connection, attrs);
    }
}

pub async fn run_storage<const N: usize>(mut flash: Flash, store: &'static BondStore<N>) -> ! {
    let mut buffer = AlignedRecord([0; RECORD_BYTES]);
    for slot in 0..N {
        if flash.read(page_address(slot), &mut buffer.0).await.is_ok() {
            store.set_peer(slot, decode_bond(slot, &buffer.0).map(peer_from_record));
        }
    }
    store.ready.store(true, Ordering::Release);

    loop {
        store.save_request.wait().await;
        let dirty = store.dirty.swap(0, Ordering::AcqRel);
        for slot in 0..N {
            if dirty & (1 << slot) == 0 {
                continue;
            }
            let address = page_address(slot);
            if flash.erase(address, address + PAGE_SIZE).await.is_err() {
                store.request_save(slot);
                Timer::after(Duration::from_millis(100)).await;
                continue;
            }
            if let Some(peer) = store.peer(slot) {
                buffer.0 = encode_bond(slot, &record_from_peer(peer));
                if flash.write(address, &buffer.0).await.is_err() {
                    store.request_save(slot);
                    Timer::after(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

const fn page_address(slot: usize) -> u32 {
    STORAGE_START + bond_page(slot) as u32 * PAGE_SIZE
}

fn record_from_peer(peer: Peer) -> BondRecord {
    let identity = peer.peer_id.as_raw();
    BondRecord {
        master_ediv: peer.master_id.ediv,
        master_rand: peer.master_id.rand,
        ltk: peer.key.ltk,
        encryption_flags: peer.key.flags,
        irk: identity.id_info.irk,
        address_flags: peer.peer_id.addr.flags,
        address: peer.peer_id.addr.bytes,
        sys_attr_len: peer.sys_attr_len,
        sys_attrs: peer.sys_attrs,
    }
}

fn peer_from_record(record: BondRecord) -> Peer {
    Peer {
        master_id: MasterId {
            ediv: record.master_ediv,
            rand: record.master_rand,
        },
        key: EncryptionInfo {
            ltk: record.ltk,
            flags: record.encryption_flags,
        },
        peer_id: IdentityKey::from_raw(raw::ble_gap_id_key_t {
            id_info: raw::ble_gap_irk_t { irk: record.irk },
            id_addr_info: raw::ble_gap_addr_t {
                _bitfield_1: raw::ble_gap_addr_t::new_bitfield_1(
                    record.address_flags & 1,
                    record.address_flags >> 1,
                ),
                addr: record.address,
            },
        }),
        sys_attr_len: record.sys_attr_len,
        sys_attrs: record.sys_attrs,
    }
}
