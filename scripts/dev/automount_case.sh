# The opening of Sonante on a board: the folder is on an NFS automount and the network
# comes some seconds later. Run it with automount_vm.sh and the automount_reader example.
state() { systemctl show -p ActiveState,Result mnt-nas.automount | xargs; }
asked() { journalctl --sync; journalctl -b --no-pager | grep -c "Got automount request for /mnt/nas" || true; }
touch /run/net-up
/job/automount_reader make /run/catalog.sqlite3 /mnt/nas/Music
umount /mnt/nas; rm /run/net-up; before=$(asked)
echo "opened without network:  $(/job/automount_reader read /run/catalog.sqlite3)"
echo "mount requests:          $(($(asked) - before))"
echo "automount:               $(state)"
touch /run/net-up; sleep 1
echo "after the network came:  $(ls /mnt/nas/Music/album 2>/dev/null | wc -l) files, $(state)"
echo "opened again:            $(/job/automount_reader read /run/catalog.sqlite3)"
