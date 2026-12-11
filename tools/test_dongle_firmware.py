import unittest
from pathlib import Path

from nocfree_uf2 import APP_BASE, APP_END, NRF52833_FAMILY_ID, UF2Image


ROOT = Path(__file__).resolve().parents[1]
RUST_DONGLE = ROOT / "firmware" / "NocFreeDirect_Dongle.uf2"


class DongleFirmwareTests(unittest.TestCase):
    def test_rust_dongle_stays_in_the_same_application_partition(self) -> None:
        self.assertTrue(RUST_DONGLE.is_file())
        image = UF2Image.load(RUST_DONGLE)
        addresses = sorted(image.blocks)
        self.assertEqual(image.family_id, NRF52833_FAMILY_ID)
        self.assertEqual(addresses[0], APP_BASE)
        self.assertLessEqual(addresses[-1] + 256, APP_END)


if __name__ == "__main__":
    unittest.main()
