#!/usr/bin/env bash
# Runs a script as root in a throwaway virtual machine that has a systemd automount of an
# NFS folder. The disk of this computer is its root, read-only; what it writes stays in its
# memory. No network, screen or sound. Needs qemu, KVM and the gcc static libraries.
#   automount_vm.sh SCRIPT [FILE...]     the files appear in /job
# In the guest: /mnt/nas is the automount; it mounts only while /run/net-up exists.
set -euo pipefail
script=$1; shift
work=$(mktemp -d "${TMPDIR:-/tmp}/automount-vm.XXXXXX"); trap 'rm -rf "$work"' EXIT
kernel=$(uname -r); modules=/usr/lib/modules/$kernel/kernel
mkdir -p "$work/root/m" "$work/root/job"
order=()
while read -r verb path _; do
  [[ $verb == insmod ]] || continue
  name=$(basename "$path" .zst); name=$(basename "$name" .xz); name=$(basename "$name" .gz)
  [[ " ${order[*]-} " == *" $name "* ]] && continue
  case $path in *.zst) zstd -dqc "$path";; *.xz) xz -dc "$path";; *.gz) gzip -dc "$path";; *) cat "$path";; esac >"$work/root/m/$name"
  order+=("$name")
done < <(for m in 9pnet_virtio 9p overlay; do modprobe -S "$kernel" --show-depends "$m"; done)
printf '%s\n' "${order[@]}" >"$work/root/m/order"
cp "$script" "$work/root/job/run.sh"; for file in "$@"; do cp "$file" "$work/root/job/"; done
cat >"$work/init.c" <<'C'
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <dirent.h>
static void must(int bad, const char *what) { if (bad) { perror(what); sleep(1); _exit(1); } }
static void copy(const char *from, const char *to, int mode) {
  char b[65536]; int i = open(from, O_RDONLY), o = open(to, O_WRONLY | O_CREAT | O_TRUNC, mode); must(i < 0 || o < 0, to);
  for (ssize_t n; (n = read(i, b, sizeof b)) > 0;) must(write(o, b, n) != n, to);
  close(i); close(o); chmod(to, mode);
}
static void text(const char *to, const char *value, int mode) {
  unlink(to); int o = open(to, O_WRONLY | O_CREAT | O_TRUNC, mode); must(o < 0, to);
  must(write(o, value, strlen(value)) < 0, to); close(o); chmod(to, mode);
}
int main(void) {
  char line[128], path[256];
  mkdir("/dev", 0755); mount("dev", "/dev", "devtmpfs", 0, 0);
  int c = open("/dev/console", O_RDWR); dup2(c, 0); dup2(c, 1); dup2(c, 2);
  FILE *f = fopen("/m/order", "r");
  while (fgets(line, sizeof line, f)) { line[strcspn(line, "\n")] = 0; snprintf(path, sizeof path, "/m/%s", line);
    int m = open(path, O_RDONLY); if (syscall(SYS_finit_module, m, "", 0)) perror(line); close(m); }
  mkdir("/lower", 0755); mkdir("/rw", 0755); mkdir("/new", 0755);
  must(mount("host", "/lower", "9p", MS_RDONLY, "trans=virtio,version=9p2000.L,cache=loose,msize=262144"), "9p");
  mount("rw", "/rw", "tmpfs", 0, 0); mkdir("/rw/up", 0755); mkdir("/rw/work", 0755);
  must(mount("root", "/new", "overlay", 0, "lowerdir=/lower,upperdir=/rw/up,workdir=/rw/work"), "overlay");
  mkdir("/new/job", 0755); mkdir("/new/mnt/nas", 0755);
  DIR *d = opendir("/job"); for (struct dirent *e; (e = readdir(d));) if (e->d_name[0] != '.') {
    char to[512]; snprintf(path, sizeof path, "/job/%s", e->d_name); snprintf(to, sizeof to, "/new/job/%s", e->d_name); copy(path, to, 0755); }
  text("/new/etc/fstab", "server.invalid:/Music /mnt/nas nfs rw,hard,_netdev,nofail,x-systemd.automount,nfsvers=3 0 0\n", 0644);
  text("/new/etc/machine-id", "00000000000000000000000000000001\n", 0444);
  text("/new/usr/bin/mount.nfs", "#!/bin/bash\n[ -e /run/net-up ] || { echo 'Network is unreachable' >&2; exit 32; }\nmkdir -p /run/store; exec mount --bind /run/store \"$2\"\n", 0755);
  text("/new/etc/systemd/system/job.service", "[Unit]\nDefaultDependencies=no\nRequires=systemd-journald.service\nWants=mnt-nas.automount\nAfter=mnt-nas.automount systemd-journald.service\n"
    "[Service]\nType=oneshot\nEnvironment=HOME=/run/home\nExecStart=/bin/bash /job/run.sh\nExecStopPost=/usr/bin/systemctl poweroff -ff\nStandardOutput=file:/dev/hvc0\nStandardError=file:/dev/hvc0\n", 0644);
  text("/new/etc/systemd/system/job.target", "[Unit]\nDefaultDependencies=no\nRequires=job.service\n", 0644);
  chdir("/new"); must(mount(".", "/", 0, MS_MOVE, 0), "move"); must(chroot("."), "chroot"); chdir("/");
  execl("/usr/lib/systemd/systemd", "systemd", "--unit=job.target", "--log-target=journal", "--show-status=false", NULL);
  must(1, "systemd");
}
C
gcc -static -O1 -o "$work/root/init" "$work/init.c"
(cd "$work/root" && find . | cpio -o -H newc --quiet) >"$work/initrd"
timeout "${VM_LIMIT:-55}" qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m 2048 -nodefaults -no-reboot -display none \
  -kernel "/usr/lib/modules/$kernel/vmlinuz" -initrd "$work/initrd" -append "console=ttyS0 quiet loglevel=3 panic=-1" \
  -virtfs local,path=/,mount_tag=host,security_model=none,readonly=on,multidevs=remap \
  -device virtio-serial-pci -chardev "file,id=out,path=$work/out" -device virtconsole,chardev=out \
  -serial "file:$work/console" </dev/null || true
cat "$work/out"
[[ -s $work/out ]] || { echo "the machine said nothing; its console:" >&2; tail -20 "$work/console" >&2; exit 1; }
