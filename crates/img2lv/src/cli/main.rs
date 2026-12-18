mod args;
mod batch;

use args::{extension, Action, Cli, Job};
use batch::{Result, Task};
use clap::{CommandFactory, Parser};
use img2lv::InputFormat;
use serde_json::{json, Value};
use std::{fs, io::Write, process::ExitCode};

fn process(job: &Job, task: &Task) -> Result<Option<Value>> {
  let input = fs::read(&task.input)?;
  let data = match &job.action {
    Action::Encode(options, _) => {
      if let Some(name) = &task.symbol {
        img2lv::image_to_c(&input, &task.input.to_string_lossy(), Some(name), *options)?
          .into_bytes()
      } else {
        img2lv::image_to_bin(&input, *options)?
      }
    }
    action => {
      let format = match extension(&task.input).as_str() {
        "c" => InputFormat::CArray,
        "bin" => InputFormat::Bin,
        _ => return Err("expected a .bin or .c input".into()),
      };
      if let Action::Info(json) = action {
        let i = img2lv::lvgl_info(&input, format)?;
        if *json {
          return Ok(Some(json!({
            "path": task.input.to_string_lossy(),
            "width": i.width,
            "height": i.height,
            "cf": i.cf.name(),
            "stride": i.stride,
            "compressed": i.compressed,
            "premultiplied": i.premultiplied,
          })));
        }
        println!(
          "{}: {}x{} {} stride={} compressed={} premultiplied={}",
          task.input.display(),
          i.width,
          i.height,
          i.cf.name(),
          i.stride,
          i.compressed,
          i.premultiplied
        );
        return Ok(None);
      }
      if job.format == "png" {
        img2lv::lvgl_to_png(&input, format)?
      } else {
        img2lv::lvgl_to_rgba(&input, format)?
      }
    }
  };
  let output = task.output.as_ref().expect("conversion requires output");
  let parent = output
    .parent()
    .filter(|p| !p.as_os_str().is_empty())
    .unwrap_or(std::path::Path::new("."));
  fs::create_dir_all(parent)?;
  let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
  tmp.write_all(&data)?;
  if job.force {
    tmp.persist(output)?;
  } else {
    tmp.persist_noclobber(output)?;
  }
  Ok(None)
}

fn run(job: Job) -> Result<ExitCode> {
  let tasks = batch::plan(&job)?;
  let mut reports = Vec::new();
  let mut failed = 0;
  for task in &tasks {
    match process(&job, task) {
      Ok(Some(report)) => reports.push(report),
      Ok(None) => (),
      Err(err) => {
        failed += 1;
        eprintln!("{}: {err}", task.input.display())
      }
    }
  }
  if matches!(job.action, Action::Info(true)) {
    println!("{}", Value::Array(reports));
  }
  if job.input.is_dir() {
    eprintln!("{} succeeded, {failed} failed", tasks.len() - failed)
  }
  Ok(if failed == 0 {
    ExitCode::SUCCESS
  } else {
    ExitCode::FAILURE
  })
}

fn main() -> ExitCode {
  let job = Cli::parse().command.resolve().unwrap_or_else(|err| {
    Cli::command()
      .error(clap::error::ErrorKind::ValueValidation, err)
      .exit()
  });
  run(job).unwrap_or_else(|err| {
    eprintln!("img2lv: {err}");
    ExitCode::FAILURE
  })
}
