mod convert;
mod epub;
mod ocr;
mod pdf;
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use nou::{
    Book,
    reading::{self, Request},
};
use std::{io, path::PathBuf};

#[derive(Parser)]
#[command(about = "Noumenon tools for Logophage", version)]
struct Options {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Validate structure, exact selectors and embedded images.
    Check { file: PathBuf },
    /// List the edition header and section hierarchy.
    Outline { file: PathBuf },
    /// Emit bounded JSON Lines for a local model.
    Read {
        file: PathBuf,
        #[arg(long, default_value_t = 4096)]
        bytes: usize,
        #[arg(long)]
        section: Option<String>,
    },
    /// Retrieve one block in context with its notes.
    Get { file: PathBuf, block: String },
    /// Generate suggested citations for words in one block.
    Words { file: PathBuf, block: String },
    /// Find exact text and generate unambiguous citations.
    Find { file: PathBuf, quote: String },
    /// Verify one citation from a JSON file or standard input.
    Resolve {
        file: PathBuf,
        citation: Option<PathBuf>,
    },
    /// Produce a new .nou edition and review report.
    Convert(convert::Options),
}

fn main() -> Result<()> {
    let opts = Options::parse();
    let citation;
    let (path, request) = match &opts.command {
        Command::Check { file } => {
            println!("{}", convert::check(file)?);
            return Ok(());
        }
        Command::Convert(args) => {
            println!("{}", convert::convert(args)?);
            return Ok(());
        }
        Command::Read {
            file,
            bytes,
            section,
        } => (
            file,
            Request::Read {
                budget: *bytes,
                section: section.as_deref(),
            },
        ),
        Command::Outline { file } => (file, Request::Outline),
        Command::Get { file, block } => (file, Request::Get(block)),
        Command::Words { file, block } => (file, Request::Words(block)),
        Command::Find { file, quote } => (file, Request::Find(quote)),
        Command::Resolve {
            file,
            citation: source,
        } => {
            citation = match source {
                Some(path) => nou::json::read(std::fs::File::open(path)?)?,
                None => {
                    nou::json::read(io::stdin().lock()).context("expected one citation on stdin")?
                }
            };
            (file, Request::Resolve(&citation))
        }
    };
    reading::run(&Book::text(path)?, request, io::stdout().lock())
}
