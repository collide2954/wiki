//! D162, S6: the protocol of the live session.
//!
//! Mode 0 reads the input as frames from a client. Each frame decodes or
//! fails without a panic, a decoded frame encodes back to its bytes, and
//! the session document takes or refuses each update without a panic.
//!
//! Mode 1 reads the input as edits of three editors. Each edit goes to the
//! server as an update, and the server sends it on. At the end all four
//! documents have the same text.
#![no_main]

use libfuzzer_sys::fuzz_target;
use loro::{ExportMode, LoroDoc};
use wiki_sync::Doc;
use wiki_sync::protocol::{ClientMessage, ServerMessage};

fn frames(mut data: &[u8]) {
    let Ok(mut doc) = Doc::new("A page of text.") else {
        return;
    };
    while let Some((&n, rest)) = data.split_first() {
        let n = usize::from(n).min(rest.len());
        let (frame, rest) = rest.split_at(n);
        data = rest;
        if let Ok(m) = ServerMessage::decode(frame) {
            assert_eq!(m.encode(), frame);
        }
        let Ok(m) = ClientMessage::decode(frame) else {
            continue;
        };
        assert_eq!(m.encode(), frame);
        match m {
            ClientMessage::Join(version) => {
                let _ = doc.since(&version);
            }
            ClientMessage::Update(update) => {
                let _ = doc.apply(&update);
            }
            ClientMessage::Presence(_) | ClientMessage::Save(_) => {}
        }
        let _ = doc.flush();
    }
}

fn editors(data: &[u8]) {
    let Ok(mut server) = Doc::new("Start.") else {
        return;
    };
    let Ok(first) = server.since(&[]) else {
        return;
    };
    let clients: Vec<LoroDoc> = (0..3)
        .map(|_| {
            let c = LoroDoc::new();
            let _ = c.import(&first);
            c
        })
        .collect();
    // Updates that the server sent and a client has not yet taken.
    let mut inbox: Vec<Vec<Vec<u8>>> = vec![Vec::new(); 3];
    for chunk in data.chunks(3) {
        let [op, at, ch] = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&b'x')];
        let who = usize::from(op % 3);
        let client = &clients[who];
        if op & 0x80 != 0 {
            // The client takes the updates that wait for it.
            for update in inbox[who].drain(..) {
                assert!(client.import(&update).is_ok());
            }
            continue;
        }
        let text = client.get_text("body");
        let len = text.len_unicode();
        let pos = usize::from(at) % (len + 1);
        let before = client.oplog_vv();
        if op & 0x40 != 0 && pos < len {
            let _ = text.delete(pos, 1);
        } else {
            let _ = text.insert(pos, &char::from(b'a' + ch % 26).to_string());
        }
        client.commit();
        let Ok(update) = client.export(ExportMode::updates(&before)) else {
            continue;
        };
        assert!(server.apply(&update).is_ok());
        for (other, queue) in inbox.iter_mut().enumerate() {
            if other != who {
                queue.push(update.clone());
            }
        }
    }
    for (client, queue) in clients.iter().zip(inbox) {
        for update in queue {
            assert!(client.import(&update).is_ok());
        }
        assert_eq!(client.get_text("body").to_string(), server.text());
    }
}

fuzz_target!(|data: &[u8]| {
    match data.split_first() {
        Some((0, rest)) => frames(rest),
        Some((1, rest)) => editors(rest),
        _ => {}
    }
});
