Two defects found by driving `voxel mcp` with a real MCP client (same rules as TASK.md: test-first, no git, offline, no new crates, headless).

1. With no window given, a real T1 MR (values 0-1853) gets the CT "brain" preset C=40 W=80, so the picture is almost completely white. CT presets are Hounsfield values and are meaningless for other modalities. For non-CT, derive the default window from the volume's own values (robust percentiles, ignoring extreme outliers), report it as `auto`, and reject CT preset names for non-CT series with a clear message.
2. Tool errors leak the absolute host path, e.g. `series 'nope' was not found in directory \\?\C:\Users\...\data\ct`. No error or result may contain anything above the server root.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
