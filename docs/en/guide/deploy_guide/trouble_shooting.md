# Common issues and troubleshooting

Find your symptom in the table, then confirm whether to run the commands on the host, in the guest, or in the workload container. Use the actual directories and variable values for your deployment. For Kata, check the kernel and collection daemon inside the guest.

| Symptom | Where to start |
| --- | --- |
| RPM installation fails, shared libraries are missing, or configurations differ | [Packages and configuration](#packages-and-configuration) |
| The collection daemon fails to start, clients cannot connect, or collection features are unavailable | [Collection daemon](#collection-daemon) |
| The agent fails to start, connect to the model, or authenticate | [Startup and model configuration](#startup-and-model-configuration) |
| A Docker or Podman container exits or cannot connect to the host daemon | [Standard container connectivity](#standard-container-connectivity) |
| Problems with Kata VM startup, shared sockets, or record export | [Virtual containers](#virtual-containers) |
| The Web UI fails to open or read records | [Web UI access](#web-ui-access) |

## Packages and configuration

- **RPM installation or shared library errors.** Check the package architecture, OS version, and repositories. Run `ldd <path to the executable>` to identify missing runtime libraries.
- **Configuration mismatch.** The collection daemon and clients must use the configuration for the same instance. Use the same RPM version for the programs, TLS runtime libraries, and plugins.

## Collection daemon

In a root terminal on the host or container host, fill in the path to your deployment directory.

```bash
SB='<absolute path to the deployment directory>'
CONF="$SB/host/actraild.conf"
actrailctl --config "$CONF" doctor
tail -n 50 "$SB/host/actraild.log"
```

`doctor` should report `storage_ready=true`. If the connection fails, check the daemon process, the configured socket path, and directory permissions. If startup fails, start with the first error in the log.

In a Kata guest, run `journalctl -u actraild.service -n 50 --no-pager` to view the collection daemon logs.

### Check the kernel and permissions

If logs or diagnostics indicate problems with kernel collection features or permissions, run the following commands in a root terminal on the system running the collection daemon. For Kata, enter the guest first.

```bash
id -u
test -r /sys/kernel/btf/vmlinux && echo BTF_OK
findmnt -t tracefs
```

- `id -u` should return `0`, and the BTF check should print `BTF_OK`. If BTF is missing, use a kernel with BTF support.
- `findmnt` should list tracefs. If tracefs is unmounted, run `mount -t tracefs tracefs /sys/kernel/tracing`.
- If permission errors persist, check whether tracefs is writable and review any capability restrictions or system security policies identified in the logs.

## Startup and model configuration

- **Executable not found.** Check that the agent is installed. In a container, check the `/opt/agent` mount and `PATH`.
- **Model connection or authentication failure.** Check the model endpoint, API key, and proxy settings as the user running the agent. The host and Docker or Podman examples use root. Kata workloads use the `actrail` user.
- **Cannot write to the working directory.** Check that the mount is writable and that the user running the agent owns the directory.

## Standard container connectivity

The examples use Docker. For Podman, follow the same steps and replace `docker` with `podman`.

- **Container exits.** Run `docker logs <container name>` to find out why.
- **Cannot connect to the host daemon.** Mount the configuration and socket directories at their original host paths and make sure the container user can access them.
- **Missing executable or runtime library.** Check the mounts for `actrailctl`, the TLS runtime libraries, and the agent executable. Also check the shared libraries inside the container.

## Virtual containers

| Symptom | What to check |
| --- | --- |
| VM fails to start | Review `journalctl -u containerd -n 50 --no-pager`. Check KVM, the Kata shim, and the executable, kernel, and image paths in `$SB/$MODE/configuration-data.toml`. `MODE` is `network` or `vsock` |
| Timeout waiting for a socket or permission denied | Check `actraild.service` in the guest. The `actrail` group must have the same GID in the guest and container. Permissions should be 0750 for the shared directory and 0660 for the sockets |
| Cannot reach the model service or export over CNI | Check the bridge, subnet, firewall, proxy variables, and domains allowed by Squid. For export, also check the Collector's listening address and the plugin endpoint |
| Export over vsock fails with StratoVirt | Check `ss -l --vsock -p` and `$SB/vsock.log` on the host and verify the forwarding port |
| Export over vsock fails with CH | Check `actrail-vsock-host-cloud-hypervisor-reconcile.path`, the forwarding service logs for the VM, and the `clh.sock_<port>` Unix socket |
| The service is running normally but no records appear | Complete a real task and search for records by trace name (`MODE-TASK_NAME`). Check `$SB/collector/service.log` and the plugin logs in the guest |

Both vsock options require a forwarding service in the guest. Run `journalctl -u actrail-vsock-guest-bridge.service -n 50 --no-pager` to view its logs.

## Web UI access

- **The page fails to open.** Check the Web service process, its listening port, and whether another process is using that port. Remote access to a Web service on `127.0.0.1` requires SSH port forwarding.
- **Record or database errors.** Make sure the Web service and collection daemon use the same configuration and have read access to the database.
