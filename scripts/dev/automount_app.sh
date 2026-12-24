# The readers of the application at the opening. Run it with automount_vm.sh and the test
# binary of src-tauri copied as sonante-tests.
/job/sonante-tests --ignored --exact --nocapture network_folders::tests::a_real_automount_outlives_an_opening_without_network 2>&1 | grep -E "^COUNT|^[0-9]+$|panicked|assert|left|right|test result|error"
