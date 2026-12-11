# pueuer

A remote client for the [pueue](https://github.com/Nukesor/pueue) daemon.

`pueuer` behaves like the standard `pueue` client — same subcommands (`add`,
`status`, `log`, `follow`, `wait`, `kill`, ...) — but connects to a
(TLS) daemon over TCP. The connection settings can be provided on the
commandline, via `PUEUER_*` environment variables, or through a TOML/YAML
config file. No local pueue configuration is required.

## Usage

```console
pueuer --host compute.example.org \
       --port 6924 \
       --cert_path /home/user/.config/pueue/certs/cert.pem \
       --secret change-me-to-your-daemon-secret \
       status
```

### Connection options

| Option | Description | Environment variable | Default |
|---|---|---|---|
| `-H, --host <HOST>` | The ip or url of the remote `pueued` server. **Required** (from any source). | `PUEUER_HOST` | — |
| `--port <PORT>` | The port `pueued` listens on. | `PUEUER_PORT` | `6924` |
| `-k, --cert_path <PATH>` | The daemon's certificate (PEM). **Required** (from any source). | `PUEUER_CERT_PATH` | — |
| `-s, --secret <SECRET>` | The daemon's shared secret. | `PUEUER_SECRET` | — |
| `--secret_file <PATH>` | Path to a file containing the shared secret. | `PUEUER_SECRET_FILE` | — |
| `-c, --config <PATH>` | A TOML or YAML config file with the options above. | `PUEUER_CONFIG` | — |

A shared secret must be provided from **some** source, but not several times
within the same layer: `pueuer` errors out if no secret is available anywhere,
or if e.g. both `--secret` and `--secret_file` are passed on the commandline.

Note that a secret passed via `--secret` is visible in your shell history and
in the process list (`ps`). Prefer `--secret_file`, the environment variable,
or the config file on shared machines.

### Config file and environment variables

Instead of passing options on every invocation, you can put them into a
config file and reference it with `--config` (or `$PUEUER_CONFIG`). The
format is derived from the file extension (`.toml`, `.yaml`, `.yml`):

```toml
# ~/.config/pueuer/config.toml
host = "compute.example.org"
port = 6924
cert_path = "/home/user/.config/pueue/certs/cert.pem"
secret_file = "/home/user/.config/pueue/shared_secret"
```

```yaml
# ~/.config/pueuer/config.yaml
host: compute.example.org
port: 6924
cert_path: /home/user/.config/pueue/certs/cert.pem
secret_file: /home/user/.config/pueue/shared_secret
```

Unknown keys are rejected, so typos fail fast. Ready-to-adapt examples for
both formats live in [`examples/`](examples/). Then simply run:

```console
pueuer --config ~/.config/pueuer/config.toml status
```

**Precedence.** Options are resolved per key from the first source that
provides a value:

1. Commandline arguments
2. `PUEUER_*` environment variables (`PUEUER_HOST`, `PUEUER_PORT`,
   `PUEUER_CERT_PATH`, `PUEUER_SECRET`, `PUEUER_SECRET_FILE`,
   `PUEUER_CONFIG`)
3. The config file (`host`, `port`, `cert_path`, `secret`, `secret_file`)

So a config file makes sense as the baseline, while single invocations can
override individual values, e.g. `pueuer --config config.toml -H
other.example.org status`.

> **Note for fish users:** plain `set` only creates a shell-local variable
> that child processes cannot see. Use `set -x` (or the one-shot prefix
> `PUEUER_HOST=... pueuer ...`, supported since fish 3.1) to export the
> variables:
>
> ```fish
> set -x PUEUER_HOST 127.0.0.1
> pueuer status
> ```

## Setting up the `pueued` server

`pueuer` only talks to a daemon that listens on TCP with TLS. By default
`pueued` listens on a Unix socket at `127.0.0.1:6924`, so the server needs a
little setup before `pueuer` can reach it:

1. **Install pueue on the server** (this provides both the `pueued` daemon and
   the standard `pueue` client): `cargo install pueue`.

2. **Make the daemon listen on TCP.** Edit (or create) the daemon's config
   file, `~/.config/pueue/pueue.yml` on the server:

   ```yaml
   shared:
     # Listen on a TCP socket instead of the default Unix socket.
     use_unix_socket: false
     # Bind address. Use 0.0.0.0 to accept connections from any interface,
     # or a specific address if the machine has several.
     host: 0.0.0.0
     # Port to listen on. Note the quotes: the port is a string in the config.
     port: "6924"
   ```

3. **Start the daemon.** Run `pueued` in the foreground for testing, or
   `pueued --daemonize` to fork into the background. For production use,
   run it under a service manager (e.g. a systemd user service) so it
   survives reboots and logouts.

4. **Collect the credentials.** On its first start, `pueued` generates a TLS
   certificate and a shared secret in its state directory (default
   `~/.local/share/pueue/`):

   - `certs/daemon.cert` — copy this file to the client machine; it is what
     `pueuer` needs as `--cert_path`.
   - `shared_secret` — the daemon's secret. Get its contents to the client
     and pass them via `--secret_file`, `--secret`, `$PUEUER_SECRET`, or the
     config file.

   Never copy `certs/daemon.key` to clients — it is the daemon's private key
   and must stay on the server.

5. **Open the port** in the server's firewall (e.g. `6924/tcp`). Traffic is
   TLS-encrypted and requires the shared secret to authenticate, but you
   should still restrict the port to the machines that need access.

From then on, any `pueuer` invocation on the client machine can use
`-H <server>` with the port and certificate from above.

### Managing the shared secret

The shared secret is **mandatory**: the daemon authenticates every connection
during the TLS handshake by comparing the secret sent by the client against
the contents of its secret file, and drops the connection on any mismatch.
It cannot be disabled, and `pueuer` likewise refuses to run without a secret
source.

**On the server**

- The daemon generates a random 512-character secret on its very first start
  and stores it in `<state dir>/shared_secret` (default
  `~/.local/share/pueue/shared_secret`, permissions `0640`). It is only
generated once — an existing file is never overwritten.
- Keep that file readable only by the daemon's user; it is the only
credential guarding the daemon.
- The secret is read **once at daemon start**. To rotate it: stop the
daemon, replace the file's contents (e.g. with `openssl rand -base64 48 |
tr -d '\n' > .../shared_secret`), restart the daemon, and update every
client. All clients using the old secret are rejected immediately after the
restart.
- Copy the secret to client machines over a secure channel (e.g.
  `scp user@server:~/.local/share/pueue/shared_secret ./pueuer-secret`
  followed by `chmod 600 ./pueuer-secret`).

**On the client**

- Prefer `--secret_file` pointing at a file with `chmod 600` permissions,
  the `PUEUER_SECRET` environment variable, or the config file's
  `secret_file`/`secret` keys — in that general order of convenience.
- Avoid `-s/--secret` on shared machines: commandline arguments are visible
  to other users via `ps` and end up in your shell history.
- The secret is taken from the first layer that provides one (commandline,
  then environment, then config file). Within a single layer, providing both
  an inline secret and a secret file is an error; providing none at all is
  also an error.

### Examples

```console
# Show the remote queue status
pueuer -H compute.example.org -k cert.pem -s mysecret

# Add a task on the remote daemon
pueuer -H compute.example.org -k cert.pem --secret_file ~/.pueue-secret add "sleep 100"

# Follow a running task, using the env-var secret and a custom port
PUEUER_SECRET=mysecret pueuer -H compute.example.org --port 1234 -k cert.pem follow 42

# Everything from a config file, overriding just the host
pueuer --config ~/.config/pueuer/config.toml -H other.example.org status

# Everything from environment variables
PUEUER_HOST=compute.example.org PUEUER_CERT_PATH=cert.pem PUEUER_SECRET_FILE=~/.pueue-secret pueuer status
```

If no subcommand is given, `pueuer` defaults to `status`, just like the
standard client.

## Building

```console
cargo build --release
```

The binary is written to `target/release/pueuer`. The crate depends on the
local pueue sources via path dependencies (`../pueue/pueue` and
`../pueue/pueue_lib`), so both repositories must be checked out next to this
one.