use crate::args::{extension, Action, Job};
use std::{
  collections::HashSet,
  fs,
  path::{Path, PathBuf},
};
use walkdir::WalkDir;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Task {
  pub input: PathBuf,
  pub output: Option<PathBuf>,
  pub symbol: Option<String>,
}

fn symbol(path: &Path) -> String {
  let file = path.file_name().unwrap().to_string_lossy();
  let stem = path.file_stem().unwrap().to_string_lossy();
  let mut name = img2lv::generate_c_symbol(&file);
  let corrected = name != stem.replace(['-', '.'], "_");
  if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
    let prefix: String = parent
      .to_string_lossy()
      .chars()
      .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
      .collect();
    name = format!("img_{prefix}_{name}");
  }
  if corrected {
    eprintln!("warning: {}: using C symbol {name}", path.display());
  }
  name
}

fn accepts(action: &Action, path: &Path) -> bool {
  let ext = extension(path);
  match action {
    Action::Encode(..) => matches!(
      ext.as_str(),
      "png"
        | "jpg"
        | "jpeg"
        | "bmp"
        | "webp"
        | "gif"
        | "tif"
        | "tiff"
        | "ico"
        | "pnm"
        | "ppm"
        | "pgm"
        | "pbm"
        | "qoi"
        | "hdr"
        | "exr"
        | "ff"
    ),
    _ => matches!(ext.as_str(), "bin" | "c"),
  }
}

pub fn plan(job: &Job) -> Result<Vec<Task>> {
  let batch = job.input.is_dir();
  let mut inputs = vec![];
  if batch {
    for entry in WalkDir::new(&job.input).sort_by_file_name() {
      let entry = entry?;
      if entry.file_type().is_file() && accepts(&job.action, entry.path()) {
        inputs.push(entry.into_path());
      }
    }
  } else if job.input.is_file() {
    inputs.push(job.input.clone())
  } else {
    return Err(format!("invalid input: {}", job.input.display()).into());
  }
  if inputs.is_empty() {
    return Err("no matching files".into());
  }
  let mut paths = HashSet::new();
  let mut symbols = HashSet::new();
  let mut tasks = Vec::new();
  for input in inputs {
    let relative = if batch {
      input.strip_prefix(&job.input)?
    } else {
      Path::new(input.file_name().unwrap())
    };
    let output = job.output.as_ref().map(|root| {
      if batch {
        root.join(relative).with_extension(&job.format)
      } else {
        root.clone()
      }
    });
    if let Some(path) = &output {
      if !paths.insert(path.to_string_lossy().to_lowercase()) {
        return Err(format!("duplicate output: {}", path.display()).into());
      }
      if path.is_symlink()
        || (path.try_exists()?
          && (!job.force || !path.is_file() || path.canonicalize()? == fs::canonicalize(&input)?))
      {
        return Err(format!("refusing to overwrite {}", path.display()).into());
      }
    }
    let symbol = match &job.action {
      Action::Encode(_, name) if job.format == "c" => {
        let name = name.clone().unwrap_or_else(|| symbol(relative));
        if !symbols.insert(name.clone()) {
          return Err(format!("duplicate C symbol: {name}").into());
        }
        Some(name)
      }
      _ => None,
    };
    tasks.push(Task {
      input,
      output,
      symbol,
    })
  }
  // A generated file may also be an ancestor of another destination.
  for task in &tasks {
    if let Some(output) = &task.output {
      for parent in output.ancestors().skip(1) {
        if paths.contains(&parent.to_string_lossy().to_lowercase())
          || parent.is_symlink()
          || (parent.try_exists()? && !parent.is_dir())
        {
          return Err(format!("output directory conflict: {}", parent.display()).into());
        }
      }
    }
  }
  Ok(tasks)
}
