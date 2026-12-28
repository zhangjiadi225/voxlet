// Keep the Rust registry authoritative for help and dispatch. Only the npm
// launcher knows the installed Node runtime and the pinned release manifest.
pub(super) fn run(operation: &str, args: &[String]) -> Result<(), String> {
    let (Some(node), Some(script)) = (
        std::env::var_os("VOXLET_NODE"),
        std::env::var_os("VOXLET_SETUP_SCRIPT"),
    ) else {
        return Err(format!(
            "Use the npm launcher: npx -y @voxlet/cli {operation}"
        ));
    };
    let status = std::process::Command::new(node)
        .arg(script)
        .arg(operation)
        .args(args)
        .status()
        .map_err(|err| format!("cannot start Voxlet {operation}: {err}"))?;
    if !status.success() {
        return Err(format!("Voxlet {operation} did not complete"));
    }
    Ok(())
}
