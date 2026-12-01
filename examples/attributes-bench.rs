use std::hint::black_box;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn git(args: &[&str]) {
    let output = Command::new("git").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn measure(mut check: impl FnMut()) -> f64 {
    check();
    let mut samples = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        check();
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    samples[3]
}

fn main() {
    let original = std::env::current_dir().unwrap();
    let paths = ["vendor/a", "vendor/a/b", "vendor/a/b/c"];
    for files in [999, 9_999, 30_000] {
        let fixture = tempfile::tempdir().unwrap();
        std::env::set_current_dir(fixture.path()).unwrap();
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(".gitattributes", "*.txt text eol=lf\n").unwrap();
        for path in paths {
            std::fs::create_dir_all(path).unwrap();
            std::fs::write(Path::new(path).join(".splice"), "").unwrap();
            std::fs::write(
                Path::new(path).join(".gitattributes"),
                "*.txt text eol=lf\n",
            )
            .unwrap();
            for i in 0..files / paths.len() {
                std::fs::write(
                    Path::new(path).join(format!("file-{i:05}.txt")),
                    "content\n",
                )
                .unwrap();
            }
        }
        git(&["add", "."]);
        git(&[
            "-c",
            "user.name=Benchmark",
            "-c",
            "user.email=benchmark@example.com",
            "commit",
            "-qm",
            "nested attribute fixture",
        ]);
        let status = measure(|| {
            for path in paths {
                let hint = git_splice::attributes::describe(path);
                assert!(hint.is_empty(), "{path}: {hint}");
                black_box(hint);
            }
        });
        let parent = measure(|| git_splice::attributes::warn_recursive(paths[0]));
        let child = measure(|| git_splice::attributes::warn_recursive(paths[2]));
        println!("{files} content files, 3 levels: status attributes {status:.2} ms; parent push attributes {parent:.2} ms; child push attributes {child:.2} ms (median of 7 warm runs)");
        std::env::set_current_dir(&original).unwrap();
    }
}
