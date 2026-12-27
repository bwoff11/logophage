mod convert;
mod epub;
mod fb2;
mod ocr;
mod pdf;
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use nou::{
    Book,
    reading::{self, Request},
};
use std::{
    fs::File,
    io::{self, BufReader},
    path::PathBuf,
};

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
        /// Include this section and all its descendants.
        #[arg(long, conflicts_with = "around")]
        section: Option<String>,
        /// Read a block and its neighbors, even across section boundaries.
        #[arg(long, value_name = "BLOCK")]
        around: Option<String>,
        /// Neighboring blocks on either side of --around.
        #[arg(long, requires = "around", default_value_t = 2)]
        radius: usize,
    },
    /// Retrieve one block in context with its notes.
    Get { file: PathBuf, block: String },
    /// Generate suggested citations for words in one block.
    Words { file: PathBuf, block: String },
    /// Find exact text and generate unambiguous citations.
    Find { file: PathBuf, quote: String },
    /// Verify a citation from a JSON file or standard input.
    Resolve {
        file: PathBuf,
        citation: Option<PathBuf>,
        /// Verify one exact citation per line and emit its context in input order.
        #[arg(long)]
        jsonl: bool,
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
            around,
            radius,
        } => (
            file,
            match around {
                Some(block) => Request::Around {
                    budget: *bytes,
                    block,
                    radius: *radius,
                },
                None => Request::Read {
                    budget: *bytes,
                    section: section.as_deref(),
                },
            },
        ),
        Command::Outline { file } => (file, Request::Outline),
        Command::Get { file, block } => (file, Request::Get(block)),
        Command::Words { file, block } => (file, Request::Words(block)),
        Command::Find { file, quote } => (file, Request::Find(quote)),
        Command::Resolve {
            file,
            citation: source,
            jsonl,
        } => {
            if *jsonl {
                let book = Book::text(file)?;
                let out = io::stdout().lock();
                return match source {
                    Some(path) => {
                        reading::resolve_lines(&book, BufReader::new(File::open(path)?), out)
                    }
                    None => reading::resolve_lines(&book, io::stdin().lock(), out),
                };
            }
            citation = match source {
                Some(path) => nou::json::read(File::open(path)?)?,
                None => {
                    nou::json::read(io::stdin().lock()).context("expected one citation on stdin")?
                }
            };
            (file, Request::Resolve(&citation))
        }
    };
    reading::run(&Book::text(path)?, request, io::stdout().lock())
}
