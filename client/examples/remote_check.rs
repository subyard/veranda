//! GUI-free check of the public client against the disposable SSH fixture.
use std::{path::PathBuf, sync::Arc};
use veranda_lib::client::Client;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(args.len(), 6);
    let client = Client::new(PathBuf::from(&args[1]), Arc::new(|_| {}));
    if args[2] == "absent" {
        let review = client.assess(&args[3], None).unwrap();
        let refused = client.connect(review.id(), true, review.fingerprint());
        assert_eq!(refused.unwrap_err().code, "yard_not_installed");
        assert!(client.connections().unwrap().is_empty());
        assert_eq!(client.fleet(None).unwrap_err().code, "yard_not_found");
    } else if args[2] == "local" {
        assert_eq!(client.fleet(None).unwrap().engine_version, args[5]);
    } else if args[2] == "trust" {
        let review = client.assess(&args[3], None).unwrap();
        assert_eq!(review.fingerprint(), args[4]);
        assert_eq!(
            client
                .connect(review.id(), false, review.fingerprint())
                .unwrap_err()
                .code,
            "consent_declined"
        );
        assert!(client.connections().unwrap().is_empty());
        let review = client.assess(&args[3], None).unwrap();
        let registered = client
            .connect(review.id(), true, review.fingerprint())
            .unwrap();
        let fleet = client.fleet(Some(registered.id)).unwrap();
        assert_eq!(fleet.engine_version, args[5]);
        assert_eq!(fleet.owner.yards.len(), 20);
    } else {
        assert_eq!(args[2], "changed");
        assert_eq!(
            client.assess(&args[3], None).err().unwrap().code,
            "host_key_changed"
        );
        let registered = client.connections().unwrap();
        assert_eq!(registered.len(), 1);
        assert_eq!(
            client
                .fleet(Some(registered[0].id.clone()))
                .unwrap_err()
                .code,
            "ssh_host_key_changed"
        );
    }
    client.shutdown();
}
