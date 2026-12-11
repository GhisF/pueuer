mod cli;

use std::io::{IsTerminal, stdout};

use clap::Parser;
use color_eyre::{Result, eyre::Context};
use crossterm::style::Stylize;
use pueue::{
    client::{
        cli::{ColorChoice, SubCommand},
        handle_command,
        style::OutputStyle,
    },
    tracing::install_tracing,
};
use pueue_lib::{
    Client, network::socket::ConnectionSettings, settings::Settings, tls::load_certificate,
};

use cli::{
    CliArguments, load_config_file, resolve_config_path, resolve_connection, resolve_secret,
};

/// This is the main entry point of the remote pueue client. \
/// In contrast to the standard pueue client, the connection settings are
/// provided via the commandline, `PUEUER_*` environment variables or a
/// TOML/YAML config file, and no local pueue configuration is required.
///
/// The following happens in here:
/// - Parse the cli
/// - Initialize logging
/// - Load the config file, if any
/// - Resolve the connection options and the shared secret
/// - Default to `status` subcommand if no subcommand was specified
/// - Initialize the [`Client`] and connect to the remote daemon
/// - Handle the command
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    // Parse commandline options.
    let mut opt = CliArguments::parse();

    // Init the logger and set the verbosity level depending on the `-v` flags.
    install_tracing(opt.verbose)?;
    color_eyre::install()?;

    // Determine the subcommand that has been called by the user.
    // If no subcommand is given, we default to the `status` subcommand without any arguments.
    let subcommand = opt.cmd.take().unwrap_or(SubCommand::Status {
        json: false,
        group: None,
        query: Vec::new(),
    });

    // Determine whether we should color/style our output or not.
    // The user can explicitly disable/enable this, otherwise we check whether we are on a TTY.
    let style_enabled = match opt.color {
        ColorChoice::Auto => stdout().is_terminal(),
        ColorChoice::Always => true,
        ColorChoice::Never => false,
    };
    let mut settings = Settings::default();
    // This client usually runs on a different machine than the daemon, so task
    // logs must be requested from the daemon instead of read from local files.
    settings.client.read_local_logs = false;
    let style = OutputStyle::new(&settings, style_enabled);

    // Only show version incompatibility warnings if we aren't supposed to output json.
    let show_version_warning = match subcommand {
        SubCommand::Status { json, .. } => !json,
        SubCommand::Log { json, .. } => !json,
        SubCommand::Group { json, .. } => !json,
        _ => true,
    };

    // Load the config file, if one was requested via --config or $PUEUER_CONFIG.
    let file_config = match resolve_config_path(opt.config.as_deref()) {
        Some(path) => Some(
            load_config_file(&path)
                .wrap_err_with(|| format!("Failed to load config file '{}'.", path.display()))?,
        ),
        None => None,
    };

    // Resolve the connection options and the shared secret from the
    // commandline, the environment and the config file.
    let connection = resolve_connection(&opt, file_config.as_ref())
        .context("Failed to resolve the connection options.")?;
    let secret = resolve_secret(&opt, file_config.as_ref())
        .context("Failed to resolve the daemon's shared secret.")?;

    // Create client to talk with the remote daemon and connect.
    let certificate = load_certificate(&connection.cert_path).wrap_err_with(|| {
        format!(
            "Failed to read certificate from '{}'.",
            connection.cert_path.display()
        )
    })?;
    let address = format!("{}:{}", connection.host, connection.port);
    let connection_settings = ConnectionSettings::TlsTcpSocket {
        host: connection.host,
        port: connection.port.to_string(),
        certificate,
    };
    let mut client = Client::new(connection_settings, &secret, show_version_warning)
        .await
        .context("Failed to initialize client.")?;

    // Prefix the command's output with the daemon we're talking to.
    // This is skipped for json output to keep stdout parseable.
    if !outputs_json(&subcommand) {
        println!("{}", daemon_prefix(&address, style_enabled));
    }

    handle_command(&mut client, settings, &style, subcommand).await?;

    Ok(())
}

/// Whether the subcommand prints json to stdout, in which case no additional
/// lines must be printed.
fn outputs_json(subcommand: &SubCommand) -> bool {
    match subcommand {
        SubCommand::Group { json, .. } => *json,
        SubCommand::Status { json, .. } => *json,
        SubCommand::Log { json, .. } => *json,
        _ => false,
    }
}

/// Build the `Pueued:<host>:<port>` prefix line. Each field gets its own
/// color when coloring is enabled.
fn daemon_prefix(address: &str, colored: bool) -> String {
    if !colored {
        return format!("Pueued:{address}");
    }

    let (host, port) = address.rsplit_once(':').unwrap_or((address, ""));
    format!(
        "{}{}{}{}{}",
        "Pueued".magenta(),
        ":".dark_grey(),
        host.cyan(),
        ":".dark_grey(),
        port.yellow(),
    )
}

#[cfg(test)]
mod tests {
    use super::daemon_prefix;

    #[test]
    fn plain_prefix_contains_the_address() {
        assert_eq!(daemon_prefix("127.0.0.1:6924", false), "Pueued:127.0.0.1:6924");
    }

    #[test]
    fn colored_prefix_contains_all_fields() {
        let line = daemon_prefix("compute.example.org:1234", true);
        assert!(line.contains("Pueued"));
        assert!(line.contains("compute.example.org"));
        assert!(line.contains("1234"));
        // ANSI escape sequences are present when coloring is enabled.
        assert!(line.contains('\u{1b}'));
    }
}
