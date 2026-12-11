"""Normalize the aggregate dependency inventories preserved in runtime stages."""
import importlib.util
import unittest

spec = importlib.util.spec_from_file_location('stage_private_runtimes', 'scripts/stage-private-runtimes.py')
stage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stage)


class RuntimeDependencyInventoryTests(unittest.TestCase):
    def test_qualified_per_library_records_keep_their_arch_packages(self):
        libraries = {
            'libb.so.1': {'arch_package': 'pkg-b'},
            'liba.so.1': {'arch_package': 'pkg-a'},
        }
        self.assertEqual(stage.dependency_inventory({'system_libraries': libraries}),
                         (['liba.so.1', 'libb.so.1'], ['pkg-a', 'pkg-b']))

    def test_aggregated_profile_inventory_is_preserved(self):
        self.assertEqual(stage.dependency_inventory({
            'system_libraries': ['libb.so.1', 'liba.so.1'],
            'arch_packages': ['pkg-b', 'pkg-a'],
        }), (['liba.so.1', 'libb.so.1'], ['pkg-a', 'pkg-b']))

    def test_invalid_aggregate_inventory_is_rejected(self):
        with self.assertRaisesRegex(ValueError, 'aggregated Arch package'):
            stage.dependency_inventory({'system_libraries': ['libx.so.1']})
        with self.assertRaisesRegex(ValueError, 'aggregated system library'):
            stage.dependency_inventory({'system_libraries': ['libx.so.1', 'libx.so.1'],
                                        'arch_packages': ['pkg-x']})


if __name__ == '__main__':
    unittest.main()
