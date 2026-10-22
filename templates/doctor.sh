# Run in the container by `sandbox doctor`. Arguments: the engine, the host
# user's UID, then for each mount its path, its access (rw or ro), and its
# filesystem on the host.
engine=$1 host_uid=$2; shift 2
echo "in the container:"
echo "  id: $(id)"
echo "  uid_map: $(tr -s ' ' < /proc/self/uid_map)"
echo "  capabilities: $(grep CapEff /proc/self/status | cut -f 2)"
failed=""
while [ $# -ge 3 ]; do
  path=$1 access=$2 fs=$3; shift 3
  owner=$(stat -c '%u:%g %A' "$path")
  if [ "$access" = ro ]; then
    echo "  $path: owner $owner, read-only as configured"
    continue
  fi
  probe="$path/.sandbox-doctor-$$"
  if err=$(touch "$probe" 2>&1) && rm -f "$probe"; then
    echo "  $path: owner $owner, writable"
  else
    echo "  $path: owner $owner, NOT writable: $err"
    failed="$failed $path:$fs:${owner%% *}"
  fi
done
[ -z "$failed" ] && { echo "every writable mount can be written"; exit 0; }
echo "likely cause:"
me=$(id -u)
if [ "$engine" != RootlessDocker ] && [ "$me" != "$host_uid" ]; then
  echo "  the container runs as UID $me, not as you ($host_uid), so it cannot write"
  echo "  your files. This is a bug in sandbox for $engine; send this report."
  exit 1
fi
for entry in $failed; do
  path=${entry%%:*}; rest=${entry#*:}; fs=${rest%%:*}; owner=${rest#*:}
  case "$fs" in
    nfs*|cifs|smb3|gpfs|lustre|ceph|glusterfs|beegfs|fuse.sshfs)
      echo "  $path is on $fs: its server checks the real user, which the container"
      echo "  does not have. Work in a copy on a local disk, such as /tmp/\$USER." ;;
    *)
      if [ "$engine" = RootlessDocker ] && [ "${owner%%:*}" != 0 ]; then
        echo "  $path does not belong to you as rootless Docker sees you: only your"
        echo "  own files show as owned by root (0) here. Access through a group or an"
        echo "  ACL is lost in the container. Give your user write access itself:"
        echo "  setfacl -R -m u:\$USER:rwX <folder> && setfacl -R -d -m u:\$USER:rwX <folder>"
      else
        echo "  $path: unclear; send this report."
      fi ;;
  esac
done
exit 1
