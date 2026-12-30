//! Installs or updates Subyard with the public client, for checks on disposable machines only.
//! Usage: install_check STORE local | STORE new DESTINATION FINGERPRINT | STORE saved ID | STORE save DESTINATION FINGERPRINT
//! With INSTALL_CHECK_WAIT the installation starts when that file exists.
//! Prints one line for each stage and ends with `installed VERSION` or `failed CODE`.
use std::sync::atomic::AtomicBool;
use std::{path::PathBuf, sync::Arc};
use veranda_lib::client::Client;
use veranda_lib::install::{Context, Failure, Stage, Target};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let client = Client::new(PathBuf::from(args[0]), Arc::new(|_| {}));
    let assess = |destination: &str, fingerprint: &str| {
        let review = client.assess(destination, None).unwrap();
        assert_eq!(review.fingerprint(), fingerprint);
        review.id().to_owned()
    };
    let result = match args[1..] {
        ["save", destination, fingerprint] => {
            let assessment = assess(destination, fingerprint);
            let saved = client.connect(&assessment, true, fingerprint);
            println!(
                "saved {}",
                saved.map_or_else(|error| error.code, |saved| saved.id)
            );
            return client.shutdown();
        }
        ["local"] => install(&client, Target::ThisComputer),
        ["saved", id] => install(&client, Target::Saved(id)),
        ["new", destination, fingerprint] => {
            let assessment = assess(destination, fingerprint);
            install(
                &client,
                Target::New {
                    assessment: &assessment,
                    fingerprint,
                },
            )
        }
        _ => panic!("unknown arguments"),
    };
    match result {
        Ok(version) => println!("installed {version}"),
        Err(failure) => println!("failed {failure:?}\n{}", failure.message()),
    }
    client.shutdown();
}

fn install(client: &Client, target: Target) -> Result<String, Failure> {
    let context = Context {
        proxy: &|_| None,
        cancel: &AtomicBool::new(false),
        stage: &|stage| {
            if !matches!(stage, Stage::Downloading { received, size } if Some(received) != size) {
                println!("stage {stage:?}");
            }
        },
    };
    let review = client.review_installation(target, &context)?;
    println!(
        "review {} installed {:?} administrator {:?}",
        review.version(),
        review.installed(),
        review.administrator()
    );
    for line in review.changes().iter().chain(review.startup_files()) {
        println!("  {line}");
    }
    if let Some(file) = std::env::var_os("INSTALL_CHECK_WAIT").map(PathBuf::from) {
        println!("waiting");
        while !file.exists() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    client
        .install(review, &context)
        .map(|version| version.to_string())
}
