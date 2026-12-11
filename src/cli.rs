//! Commandline interface and connection option resolution for `pueuer`.
//!
//! The connection options can be provided in three layers, checked in this
//! order of precedence:
//! 1. Commandline arguments.
//! 2. `PUEUER_`-prefixed environment variables.
//! 3. A TOML or YAML config file, referenced via `--config` or
//!    `$PUEUER_CONFIG`.

use std::path::{Path, PathBuf};

use clap::Parser;
use color_eyre::eyre::{bail, eyre, Result};
use pueue::client::cli::{ColorChoice, SubCommand};
use serde::Deserialize;

/// Environment variable pointing to a TOML or YAML config file with the
/// connection options.
pub const PUEUER_CONFIG_ENV: &str = "PUEUER_CONFIG";
/// Environment variable with the ip or url of the remote pueued server.
pub const PUEUER_HOST_ENV: &str = "PUEUER_HOST";
/// Environment variable with the port of the remote pueued server.
pub const PUEUER_PORT_ENV: &str = "PUEUER_PORT";
/// Environment variable with the path to the daemon's certificate.
pub const PUEUER_CERT_PATH_ENV: &str = "PUEUER_CERT_PATH";
/// Environment variable with the daemon's shared secret.
pub const PUEUER_SECRET_ENV: &str = "PUEUER_SECRET";
/// Environment variable with the path to a file containing the daemon's
/// shared secret.
pub const PUEUER_SECRET_FILE_ENV: &str = "PUEUER_SECRET_FILE";

/// Default port on which `pueued` listens for TCP/TLS connections.
pub const DEFAULT_PORT: u16 = 6924;

/// This is the same CLI as the standard `pueue` client, but the connection
/// settings are provided via the commandline, the environment or a config
/// file instead of being read from pueue's own configuration.
#[derive(Parser, Debug)]
#[command(
    name = "pueuer",
    about = concat!(
        "Interact with a remote Pueue daemon\n\n",
        "Connection options can also be provided via PUEUER_* environment \
         variables or a TOML/YAML config file (--config).\n\n",
        "Use the `--help` long form to get detailed help output on each subcommand!"
    ),
    version
)]
pub struct CliArguments {
    /// Verbose mode (-v, -vv, -vvv)
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Colorize the output; auto enables color output when connected to a tty.
    #[arg(long, value_enum, default_value = "auto")]
    pub color: ColorChoice,

    /// The ip or url of the remote pueued server. \
    /// Can also be set via $PUEUER_HOST or the config file.
    #[arg(short = 'H', long, value_name = "HOST")]
    pub host: Option<String>,

    /// The port on which the remote pueued server listens. \
    /// Can also be set via $PUEUER_PORT or the config file.
    #[arg(long, value_name = "PORT")]
    pub port: Option<u16>,

    /// The path to the daemon's certificate. \
    /// Can also be set via $PUEUER_CERT_PATH or the config file.
    #[arg(short = 'k', long = "cert_path", value_name = "PATH")]
    pub cert_path: Option<PathBuf>,

    /// The daemon's shared secret. \
    /// Takes precedence over $PUEUER_SECRET and the config file's `secret`/
    /// `secret_file` keys. Mutually exclusive with --secret_file.
    #[arg(short = 's', long, value_name = "SECRET")]
    pub secret: Option<String>,

    /// The path to a file containing the daemon's shared secret. \
    /// Takes precedence over $PUEUER_SECRET_FILE and the config file's
    /// `secret`/`secret_file` keys. Mutually exclusive with --secret.
    #[arg(long = "secret_file", value_name = "PATH")]
    pub secret_file: Option<PathBuf>,

    /// A TOML or YAML config file with the connection options. \
    /// The format is derived from the file extension (.toml, .yaml, .yml). \
    /// Can also be set via $PUEUER_CONFIG.
    #[arg(short, long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub cmd: Option<SubCommand>,
}

/// The connection options as they can be stored in a config file.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    /// The ip or url of the remote pueued server.
    pub host: Option<String>,
    /// The port on which the remote pueued server listens.
    pub port: Option<u16>,
    /// The path to the daemon's certificate.
    pub cert_path: Option<PathBuf>,
    /// The daemon's shared secret.
    pub secret: Option<String>,
    /// The path to a file containing the daemon's shared secret.
    pub secret_file: Option<PathBuf>,
}

/// The fully resolved connection options.
#[derive(Debug)]
pub struct ConnectionOptions {
    pub host: String,
    pub port: u16,
    pub cert_path: PathBuf,
}

/// Read an environment variable, treating an empty value as unset.
fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Determine the config file path from the commandline or `$PUEUER_CONFIG`.
pub fn resolve_config_path(cli_config: Option<&Path>) -> Option<PathBuf> {
    cli_config
        .map(PathBuf::from)
        .or_else(|| env_var(PUEUER_CONFIG_ENV).map(PathBuf::from))
}

/// Parse a TOML or YAML config file. The format is derived from the file
/// extension; for unknown extensions the file is tried as TOML first and
/// then as YAML.
pub fn load_config_file(path: &Path) -> Result<FileConfig> {
    let content = std::fs::read_to_string(path)
        .map_err(|err| eyre!("Failed to read config file '{}': {err}", path.display()))?;

    let parse_toml = || toml::from_str(&content).map_err(|err| eyre!("not valid TOML: {err}"));
    let parse_yaml =
        || serde_saphyr::from_str(&content).map_err(|err| eyre!("not valid YAML: {err}"));

    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("toml") => parse_toml()
            .map_err(|err| eyre!("Failed to parse TOML config '{}': {err}", path.display())),
        Some("yaml") | Some("yml") => parse_yaml()
            .map_err(|err| eyre!("Failed to parse YAML config '{}': {err}", path.display())),
        _ => match parse_toml() {
            Ok(config) => Ok(config),
            Err(toml_err) => parse_yaml().map_err(|yaml_err| {
                eyre!(
                    "Failed to parse config '{}': {toml_err} and {yaml_err}",
                    path.display()
                )
            }),
        },
    }
}

/// Resolve the connection options from the commandline, the environment and
/// the config file, in this order of precedence. `host` and `cert_path` are
/// required; `port` falls back to [DEFAULT_PORT].
pub fn resolve_connection(
    cli: &CliArguments,
    file_config: Option<&FileConfig>,
) -> Result<ConnectionOptions> {
    let host = cli
        .host
        .clone()
        .or_else(|| env_var(PUEUER_HOST_ENV))
        .or_else(|| file_config.and_then(|config| config.host.clone()))
        .ok_or_else(|| {
            eyre!(
                "No host provided. Use --host, ${PUEUER_HOST_ENV} or the config file's 'host' key."
            )
        })?;

    let port_from_env = match env_var(PUEUER_PORT_ENV) {
        Some(value) => Some(
            value
                .parse::<u16>()
                .map_err(|err| eyre!("Invalid value '{value}' in ${PUEUER_PORT_ENV}: {err}"))?,
        ),
        None => None,
    };
    let port = cli
        .port
        .or(port_from_env)
        .or_else(|| file_config.and_then(|config| config.port))
        .unwrap_or(DEFAULT_PORT);

    let cert_path = cli
        .cert_path
        .clone()
        .or_else(|| env_var(PUEUER_CERT_PATH_ENV).map(PathBuf::from))
        .or_else(|| file_config.and_then(|config| config.cert_path.clone()))
        .ok_or_else(|| {
            eyre!(
                "No certificate provided. Use --cert_path, ${PUEUER_CERT_PATH_ENV} or the \
                 config file's 'cert_path' key."
            )
        })?;

    Ok(ConnectionOptions {
        host,
        port,
        cert_path,
    })
}

/// Resolve the daemon's shared secret from the commandline, the environment
/// and the config file, in this order of precedence:
/// 1. `--secret` / `--secret_file`.
/// 2. `$PUEUER_SECRET` / `$PUEUER_SECRET_FILE`.
/// 3. The config file's `secret` / `secret_file` keys.
///
/// Within one layer, providing both an inline secret and a secret file is an
/// error to avoid silently ignoring user input.
pub fn resolve_secret(cli: &CliArguments, file_config: Option<&FileConfig>) -> Result<Vec<u8>> {
    let layers: [(String, Option<String>, Option<PathBuf>); 3] = [
        (
            "--secret and --secret_file".to_string(),
            cli.secret.clone(),
            cli.secret_file.clone(),
        ),
        (
            format!("${PUEUER_SECRET_ENV} and ${PUEUER_SECRET_FILE_ENV}"),
            env_var(PUEUER_SECRET_ENV),
            env_var(PUEUER_SECRET_FILE_ENV).map(PathBuf::from),
        ),
        (
            "the config file's 'secret' and 'secret_file' keys".to_string(),
            file_config.and_then(|config| config.secret.clone()),
            file_config.and_then(|config| config.secret_file.clone()),
        ),
    ];

    for (label, inline_secret, secret_file) in layers {
        if inline_secret.is_some() && secret_file.is_some() {
            bail!(
                "Conflicting shared secret sources in {label}: \
                 provide only one of them."
            );
        }

        if let Some(secret) = inline_secret {
            return Ok(secret.into_bytes());
        }

        if let Some(path) = secret_file {
            return std::fs::read(&path)
                .map_err(|err| eyre!("Failed to read secret from '{}': {err}", path.display()));
        }
    }

    bail!(
        "No shared secret provided. Use --secret, --secret_file, \
         ${PUEUER_SECRET_ENV}, ${PUEUER_SECRET_FILE_ENV} or the config file's \
         'secret'/'secret_file' keys."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_connection_options() {
        let args = CliArguments::try_parse_from([
            "pueuer",
            "-H",
            "compute.example.org",
            "--port",
            "1234",
            "-k",
            "cert.pem",
            "-s",
            "secret",
            "status",
        ])
        .expect("failed to parse args");

        assert_eq!(args.host.as_deref(), Some("compute.example.org"));
        assert_eq!(args.port, Some(1234));
        assert_eq!(args.cert_path, Some(PathBuf::from("cert.pem")));
        assert_eq!(args.secret.as_deref(), Some("secret"));
        assert!(args.config.is_none());
        assert!(matches!(args.cmd, Some(SubCommand::Status { .. })));
    }

    #[test]
    fn connection_options_are_optional_on_the_commandline() {
        // They can come from the environment or a config file instead.
        let args =
            CliArguments::try_parse_from(["pueuer", "status"]).expect("failed to parse args");
        assert!(args.host.is_none());
        assert!(args.port.is_none());
        assert!(args.cert_path.is_none());
    }

    #[test]
    fn parses_config_option() {
        let args = CliArguments::try_parse_from([
            "pueuer",
            "--config",
            "/etc/pueuer/config.toml",
            "status",
        ])
        .expect("failed to parse args");
        assert_eq!(args.config, Some(PathBuf::from("/etc/pueuer/config.toml")));
    }

    #[test]
    fn resolves_connection_from_cli() {
        let args = CliArguments {
            host: Some("cli.example.org".into()),
            port: Some(1),
            cert_path: Some("cli.pem".into()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };

        let connection = resolve_connection(&args, None).expect("should resolve");
        assert_eq!(connection.host, "cli.example.org");
        assert_eq!(connection.port, 1);
        assert_eq!(connection.cert_path, PathBuf::from("cli.pem"));
    }

    #[test]
    fn resolves_connection_from_config_file() {
        let args = CliArguments::try_parse_from(["pueuer"]).unwrap();
        let file_config = FileConfig {
            host: Some("file.example.org".into()),
            port: Some(2),
            cert_path: Some("file.pem".into()),
            secret: None,
            secret_file: None,
        };

        let connection = resolve_connection(&args, Some(&file_config)).expect("should resolve");
        assert_eq!(connection.host, "file.example.org");
        assert_eq!(connection.port, 2);
        assert_eq!(connection.cert_path, PathBuf::from("file.pem"));
    }

    #[test]
    fn cli_overrides_config_file() {
        let args = CliArguments {
            host: Some("cli.example.org".into()),
            port: None,
            cert_path: None,
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };
        let file_config = FileConfig {
            host: Some("file.example.org".into()),
            port: Some(2),
            cert_path: Some("file.pem".into()),
            secret: None,
            secret_file: None,
        };

        let connection = resolve_connection(&args, Some(&file_config)).expect("should resolve");
        assert_eq!(connection.host, "cli.example.org");
        // Port and cert fall through to the config file.
        assert_eq!(connection.port, 2);
        assert_eq!(connection.cert_path, PathBuf::from("file.pem"));
    }

    #[test]
    fn port_defaults_when_nothing_is_provided() {
        let args = CliArguments {
            host: Some("host".into()),
            port: None,
            cert_path: Some("cert.pem".into()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };

        let connection = resolve_connection(&args, None).expect("should resolve");
        assert_eq!(connection.port, DEFAULT_PORT);
    }

    #[test]
    fn missing_host_and_certificate_are_errors() {
        let args = CliArguments::try_parse_from(["pueuer"]).unwrap();

        let err = resolve_connection(&args, None).expect_err("should error");
        assert!(err.to_string().contains("No host"));

        let args = CliArguments {
            host: Some("host".into()),
            ..args
        };
        let err = resolve_connection(&args, None).expect_err("should error");
        assert!(err.to_string().contains("No certificate"));
    }

    #[test]
    fn loads_toml_config() {
        let path = std::env::temp_dir().join("pueuer_test_config.toml");
        std::fs::write(
            &path,
            "host = \"toml.example.org\"\nport = 1234\ncert_path = \"/tmp/cert.pem\"\n",
        )
        .expect("failed to write test config");

        let config = load_config_file(&path).expect("should parse");
        assert_eq!(config.host.as_deref(), Some("toml.example.org"));
        assert_eq!(config.port, Some(1234));
        assert_eq!(config.cert_path, Some(PathBuf::from("/tmp/cert.pem")));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn loads_yaml_config() {
        let path = std::env::temp_dir().join("pueuer_test_config.yaml");
        std::fs::write(
            &path,
            "host: yaml.example.org\nport: 4321\ncert_path: /tmp/cert.pem\n",
        )
        .expect("failed to write test config");

        let config = load_config_file(&path).expect("should parse");
        assert_eq!(config.host.as_deref(), Some("yaml.example.org"));
        assert_eq!(config.port, Some(4321));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn unknown_config_keys_are_rejected() {
        let path = std::env::temp_dir().join("pueuer_test_config.toml");
        std::fs::write(&path, "hst = \"typo.example.org\"\n").expect("failed to write");

        assert!(load_config_file(&path).is_err());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn resolves_secret_from_cli() {
        let args = CliArguments {
            secret: Some("inline".into()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };

        let secret = resolve_secret(&args, None).expect("should resolve");
        assert_eq!(secret, b"inline".to_vec());
    }

    #[test]
    fn resolves_secret_from_config_file() {
        let args = CliArguments::try_parse_from(["pueuer"]).unwrap();
        let file_config = FileConfig {
            secret: Some("from-config".into()),
            ..Default::default()
        };

        let secret = resolve_secret(&args, Some(&file_config)).expect("should resolve");
        assert_eq!(secret, b"from-config".to_vec());
    }

    #[test]
    fn resolves_secret_from_secret_file() {
        let path = std::env::temp_dir().join("pueuer_test_secret");
        std::fs::write(&path, "from-file").expect("failed to write test secret");

        let args = CliArguments {
            secret_file: Some(path.clone()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };
        let secret = resolve_secret(&args, None).expect("should resolve");
        assert_eq!(secret, b"from-file".to_vec());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn cli_secret_overrides_config_file() {
        let args = CliArguments {
            secret: Some("cli-wins".into()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };
        let file_config = FileConfig {
            secret: Some("loses".into()),
            ..Default::default()
        };

        let secret = resolve_secret(&args, Some(&file_config)).expect("should resolve");
        assert_eq!(secret, b"cli-wins".to_vec());
    }

    #[test]
    fn conflicting_sources_in_one_layer_are_rejected() {
        let args = CliArguments {
            secret: Some("inline".into()),
            secret_file: Some("file".into()),
            ..CliArguments::try_parse_from(["pueuer"]).unwrap()
        };

        let err = resolve_secret(&args, None).expect_err("should error");
        assert!(err.to_string().contains("only one"));
    }

    #[test]
    fn missing_secret_is_an_error() {
        let args = CliArguments::try_parse_from(["pueuer"]).unwrap();

        let err = resolve_secret(&args, None).expect_err("should error");
        assert!(err.to_string().contains("No shared secret"));
    }
}
