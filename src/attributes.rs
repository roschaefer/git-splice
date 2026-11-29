//! Spike for #311: the checkout attributes Git gives a splice's files in the
//! monorepo, compared with those upstream's own .gitattributes give them.

use crate::repo::*;
use crate::util::*;

/// The attributes that change what a checkout writes, or what git add stores.
pub const CHECKOUT_ATTRIBUTES: [&str; 6] = [
    "text",
    "eol",
    "filter",
    "ident",
    "working-tree-encoding",
    "crlf",
];

/// One attribute of one file that differs.
pub struct Difference {
    pub file: String,
    pub attribute: String,
    pub monorepo: String,
    pub upstream: String,
}

/// "<attribute> <value>" for each of <names> and each checkout attribute, in
/// order, as tree <tree>'s .gitattributes give <prefix><name>.
fn values(tree: &str, prefix: &str, names: &[String]) -> Option<Vec<(String, String)>> {
    let mut input = Vec::new();
    for name in names {
        input.extend_from_slice(prefix.as_bytes());
        input.extend_from_slice(name.as_bytes());
        input.push(0);
    }
    let source = format!("--source={tree}");
    let mut args = vec!["check-attr", "-z", "--stdin", &source];
    args.extend_from_slice(&CHECKOUT_ATTRIBUTES);
    let output = git(&args).q().input(input).bytes()?;
    Some(
        nul_fields(&output)
            .chunks_exact(3)
            .map(|record| (record[1].clone(), record[2].clone()))
            .collect(),
    )
}

/// The files of splice <path> that a push would send: those HEAD changed
/// since the synced commit, or all of them where it isn't here.
fn pushed_files(path: &str, folder: &str) -> Option<Vec<String>> {
    let synced = splice_config(path, "commit", "HEAD");
    let all = std::env::var_os("GIT_SPLICE_SPIKE_ALL_FILES").is_some();
    // A synced commit that isn't here, never fetched or gone: all files.
    let here = !synced.is_empty()
        && git(&["cat-file", "-e", &format!("{synced}^{{commit}}")])
            .q()
            .ok();
    let output = if !here || all {
        git(&["ls-tree", "-r", "-z", "--name-only", folder]).bytes()?
    } else {
        git(&[
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            "--diff-filter=d",
            &synced,
            folder,
        ])
        .q()
        .bytes()?
    };
    Some(
        nul_fields(&output)
            .into_iter()
            .filter(|name| !name.is_empty() && name != STATE_FILE)
            .collect(),
    )
}

/// The checkout attributes of the files a push of splice <path> sends that
/// differ between HEAD's monorepo and upstream's view, HEAD's folder alone.
pub fn differences(path: &str) -> Option<Vec<Difference>> {
    let folder = folder_tree("HEAD", path)?;
    let names = pushed_files(path, &folder)?;
    if names.is_empty() {
        return Some(Vec::new());
    }
    let monorepo = values("HEAD", &format!("{path}/"), &names)?;
    let upstream = values(&folder, "", &names)?;
    let per_file = CHECKOUT_ATTRIBUTES.len();
    let mut found = Vec::new();
    for (i, (here, there)) in monorepo.iter().zip(&upstream).enumerate() {
        if here.1 != there.1 {
            found.push(Difference {
                file: names[i / per_file].clone(),
                attribute: here.0.clone(),
                monorepo: here.1.clone(),
                upstream: there.1.clone(),
            });
        }
    }
    Some(found)
}

/// The differences for splice <path> as one hint, empty if there are none.
pub fn describe(path: &str) -> String {
    let Some(found) = differences(path) else {
        return "could not compare its attributes with upstream's (git check-attr failed)"
            .to_string();
    };
    let Some(first) = found.first() else {
        return String::new();
    };
    let files = {
        let mut files: Vec<&str> = found.iter().map(|d| d.file.as_str()).collect();
        files.dedup();
        files.len()
    };
    let first_file: Vec<String> = found
        .iter()
        .filter(|d| d.file == first.file)
        .map(|d| {
            format!(
                "{} {} here, {} in upstream",
                d.attribute, d.monorepo, d.upstream
            )
        })
        .collect();
    let more = match files {
        1 => String::new(),
        2 => " and 1 more file".to_string(),
        n => format!(" and {} more files", n - 1),
    };
    format!(
        "attributes differ from upstream's: {}: {}{more}",
        first.file,
        first_file.join(", ")
    )
}
