Next: let AI agents use the engine directly, with no window and no human clicking (same rules as TASK.md: test-first, no git, offline, no new crates, headless).

`voxel mcp <root-dir>`: a Model Context Protocol server over stdio (JSON-RPC 2.0, newline-delimited; initialize, notifications/initialized, ping, tools/list, tools/call), written with serde_json only. Follow the current MCP specification.

Tools: list series (including what was skipped and why), render slice, render MIP (both return PNG image content plus a JSON text with plane, index, size, mm per pixel, window and which patient direction is at each screen edge), probe a voxel, and region statistics (min, max, mean, standard deviation and area in mm2 of a rectangle or circle on a native slice, in rescaled units).
- Window presets by name (lung, soft-tissue, bone, brain) besides explicit C,W; when no window is given choose a sensible one for the modality and say which.
- Images returned to an agent are capped in size (default 768 px on the long side, configurable) and the reported mm per pixel matches the returned image. Existing CLI output stays byte-identical.
- Read-only and confined: only directories under <root-dir>, no traversal through `..`, absolute paths or links; nothing is written to disk; no network. Error messages and results carry no patient name, ID or birth date.
- A loaded volume is cached so repeated calls are fast.
- Bad requests produce JSON-RPC or tool errors, never a crash.
README: how to register it in an MCP client, and a clear warning that whatever the agent sees (images may contain burned-in patient text) goes to the model provider, so use it only with public or properly de-identified studies unless the model runs locally.
Finish with cargo test and clippy passing; update docs/decisions.md.
