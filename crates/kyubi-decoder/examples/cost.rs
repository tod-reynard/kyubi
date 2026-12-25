// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Temporary: what a decoding process costs (D850). `cost <kyubi-decoder>
//! <corpus>` prints medians in microseconds.
#![allow(clippy::all, clippy::pedantic, clippy::restriction, missing_docs)]

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::Instant;

use kyubi_decoder::wire::{Head, Hello, Kind, Question};
use kyubi_decoder::{Decoder, MEMORY, Program};
use kyubi_platform::spawn_confined;

fn median(mut all: Vec<u128>) -> String {
    all.sort_unstable();
    let at = |p: usize| all[(all.len() - 1) * p / 100];
    format!(
        "median {} us, p90 {} us, worst {} us",
        at(50),
        at(90),
        at(100)
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let program = Path::new(&args[0]);
    let corpus = Path::new(&args[1]);
    let photo = std::fs::read(corpus.join("photo-camera.jpg")).unwrap();
    let small = std::fs::read(corpus.join("plain.png")).unwrap();

    let start = |file: Option<&[u8]>| {
        let from = Instant::now();
        let (process, mut pipes) = spawn_confined(program, &[], MEMORY).unwrap();
        let hello = Hello::read(&mut pipes.output).unwrap();
        assert_eq!(hello.reached, 0);
        if let Some(file) = file {
            let question = Question {
                id: 1,
                kind: Kind::Avatar,
                side: 96,
                bytes: file.len() as u64,
            };
            question.write(&mut pipes.input).unwrap();
            pipes.input.write_all(file).unwrap();
            let (w, h) = Head::read(&mut pipes.output).unwrap().size.unwrap();
            let mut pixels = vec![0; (w * h * 4) as usize];
            pipes.output.read_exact(&mut pixels).unwrap();
        }
        let took = from.elapsed().as_micros();
        drop(process);
        (took, from.elapsed().as_micros() - took)
    };
    let _warm = (start(None), start(None));
    let runs: Vec<_> = (0..100).map(|_| start(None)).collect();
    println!(
        "COST start to confined: {}",
        median(runs.iter().map(|r| r.0).collect())
    );
    println!(
        "COST ending it: {}",
        median(runs.iter().map(|r| r.1).collect())
    );
    println!(
        "COST fresh process, one small PNG: {}",
        median((0..100).map(|_| start(Some(&small)).0).collect())
    );
    println!(
        "COST fresh process, one photo: {}",
        median((0..100).map(|_| start(Some(&photo)).0).collect())
    );

    let decoder = Decoder::new(Program::at(program.into()));
    for (name, file) in [("small PNG", &small), ("photo", &photo)] {
        let mut took = Vec::new();
        for _ in 0..100 {
            let file = file.clone();
            let from = Instant::now();
            decoder.picture(Kind::Avatar, 96, file).unwrap();
            took.push(from.elapsed().as_micros());
        }
        println!("COST running process, one {name}: {}", median(took));
    }
}
