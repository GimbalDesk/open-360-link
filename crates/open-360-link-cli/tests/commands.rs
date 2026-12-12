use std::process::Command;

#[test]
fn invalid_camera_commands_report_actionable_json_and_fail() {
    for (args, field) in [
        ("ptz zoom 999", "zoom"),
        ("ptz move --pan-speed 85 --pan-dir 1", "speed"),
        ("ptz move --tilt-speed 2 --tilt-dir -4", "direction"),
        ("mode set deskview --zoom 99", "zoom"),
        ("preset save 6", "preset"),
        ("preset delete 40", "preset"),
        ("image set --brightness 500", "brightness"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_open-360-link-ctl"))
            .args(["--mock", "link2", "--json"])
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args}");
        let reply: serde_json::Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{args}: {}", String::from_utf8_lossy(&output.stderr)));
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].as_str().unwrap().contains(field), "{args}");
    }
}
