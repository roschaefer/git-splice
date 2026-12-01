//! Spike for #311: the checkout attributes Git gives a splice's files in the
//! immediate parent, compared with those upstream's own .gitattributes give them.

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
    pub parent: String,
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

pub fn differences(path: &str) -> Option<Vec<Difference>> {
    differences_in(path, None)
}

fn differences_in(path: &str, scope: Option<&str>) -> Option<Vec<Difference>> {
    let prefix = match scope {
        Some(scope) => Some(format!("{}/", scope.strip_prefix(&format!("{path}/"))?)),
        None => None,
    };
    let state_file = format!("{}{STATE_FILE}", prefix.as_deref().unwrap_or(""));
    let folder = folder_tree("HEAD", path)?;
    let output = git(&["ls-tree", "-r", "-z", "--name-only", &folder]).bytes()?;
    let names: Vec<String> = nul_fields(&output)
        .into_iter()
        .filter(|name| !name.is_empty() && name != &state_file)
        .filter(|name| {
            prefix
                .as_ref()
                .is_none_or(|prefix| name.starts_with(prefix))
        })
        .collect();
    if names.is_empty() {
        return Some(Vec::new());
    }
    let parent = splice_above_in("HEAD", path);
    let (parent_tree, relative) = match parent {
        Some(parent) => (
            folder_tree("HEAD", &parent)?,
            path.strip_prefix(&format!("{parent}/"))?.to_string(),
        ),
        None => ("HEAD".to_string(), path.to_string()),
    };
    let parent = values(&parent_tree, &format!("{relative}/"), &names)?;
    let upstream = values(&folder, "", &names)?;
    let per_file = CHECKOUT_ATTRIBUTES.len();
    let mut found = Vec::new();
    for (i, (here, there)) in parent.iter().zip(&upstream).enumerate() {
        if here.1 != there.1 {
            found.push(Difference {
                file: names[i / per_file].clone(),
                attribute: here.0.clone(),
                parent: here.1.clone(),
                upstream: there.1.clone(),
            });
        }
    }
    Some(found)
}

/// The differences for splice <path> as one hint, empty if there are none.
pub fn describe(path: &str) -> String {
    describe_in(path, None)
}

fn describe_in(path: &str, scope: Option<&str>) -> String {
    let Some(found) = differences_in(path, scope) else {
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
    let context = splice_above_in("HEAD", path)
        .map(|parent| format!("in parent {parent}/"))
        .unwrap_or_else(|| "here".to_string());
    let first_file: Vec<String> = found
        .iter()
        .filter(|d| d.file == first.file)
        .map(|d| {
            format!(
                "{} {} {context}, {} in upstream",
                d.attribute, d.parent, d.upstream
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

pub fn warn_recursive(path: &str) {
    let mut ancestors = Vec::new();
    let mut above = splice_above_in("HEAD", path);
    while let Some(parent) = above {
        above = splice_above_in("HEAD", &parent);
        ancestors.push(parent);
    }
    for ancestor in ancestors.iter().rev() {
        let attributes = describe_in(ancestor, Some(path));
        if !attributes.is_empty() {
            log_warn(format!("{ancestor}: {attributes}"));
        }
    }
    let Some(folder) = folder_tree("HEAD", path) else {
        log_warn(format!(
            "{path}: could not read its tree to compare attributes"
        ));
        return;
    };
    let Some(output) = git(&["ls-tree", "-r", "-z", "--name-only", &folder]).bytes() else {
        log_warn(format!(
            "{path}: could not list its nested splices to compare attributes"
        ));
        return;
    };
    let mut paths = vec![path.to_string()];
    paths.extend(nul_fields(&output).iter().filter_map(|file| {
        file.strip_suffix(&format!("/{STATE_FILE}"))
            .map(|child| format!("{path}/{child}"))
    }));
    for boundary in paths {
        let attributes = describe(&boundary);
        if !attributes.is_empty() {
            log_warn(format!("{boundary}: {attributes}"));
        }
    }
}
