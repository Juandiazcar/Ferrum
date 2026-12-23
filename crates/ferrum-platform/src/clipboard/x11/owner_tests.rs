//! Serving the copied texts to good, slow and hostile requestors.

use super::super::fake::{ATOMS, Fake, PLAIN_UTF8, PNG, STRING, UTF8};
use super::*;

const REQUESTOR: Window = 50;
const PROPERTY: Atom = 200;

struct Serving {
    server: Fake,
    owner: Owner,
    now: Instant,
}

impl Serving {
    fn new(text: &str) -> Self {
        let mut owner = Owner::default();
        owner.hold(Board::Clipboard, text, 1_234);
        Self { server: Fake::default(), owner, now: Instant::now() }
    }

    fn ask(&mut self, (selection, target): (Atom, Atom), property: Atom) -> Atom {
        let request = Request { requestor: REQUESTOR, selection, target, property, time: 0 };
        self.owner.request((&mut self.server, &ATOMS), &request, self.now);
        *self.server.answers.last().unwrap()
    }

    fn at(&self, property: Atom) -> (Atom, Vec<u8>) {
        self.server.properties[&(REQUESTOR, property)].clone()
    }

    /// The requestor deletes the property: it took what was there.
    fn take(&mut self, property: Atom) -> Vec<u8> {
        let (_, bytes) = self.server.properties.remove(&(REQUESTOR, property)).unwrap();
        self.owner.taken(&mut self.server, (REQUESTOR, property), self.now);
        bytes
    }
}

#[test]
fn targets_the_time_and_each_text_format_are_answered() {
    let mut serving = Serving::new("añ€");
    let clipboard = ATOMS.clipboard;
    assert_eq!(serving.ask((clipboard, ATOMS.targets), PROPERTY), PROPERTY);
    let (kind, list) = serving.at(PROPERTY);
    let list: Vec<Atom> = words(&list).collect();
    assert_eq!(kind, ATOMS.atom);
    let needed = [ATOMS.targets, ATOMS.multiple, ATOMS.timestamp, UTF8, PLAIN_UTF8, STRING];
    assert!(needed.iter().all(|target| list.contains(target)) && !list.contains(&PNG));
    serving.ask((clipboard, ATOMS.timestamp), PROPERTY);
    assert_eq!(serving.at(PROPERTY), (ATOMS.integer, Fake::bytes(Value::Words(&[1_234]))));
    serving.ask((clipboard, UTF8), PROPERTY);
    assert_eq!(serving.at(PROPERTY), (UTF8, "añ€".into()));
    serving.ask((clipboard, STRING), PROPERTY);
    assert_eq!(serving.at(PROPERTY), (STRING, vec![b'a', 0xf1, b'?']));
    assert_eq!(serving.ask((clipboard, PNG), PROPERTY), NONE, "refused, not silent");
    assert_eq!(serving.ask((clipboard, UTF8), NONE), UTF8, "an old requestor");
}

#[test]
fn each_selection_has_its_text_until_another_program_takes_it() {
    let mut serving = Serving::new("copied");
    assert_eq!(serving.ask((ATOMS.primary, UTF8), PROPERTY), NONE, "not Ferrum's");
    serving.owner.hold(Board::Primary, "selected", 5);
    serving.ask((ATOMS.primary, UTF8), PROPERTY);
    assert_eq!(serving.at(PROPERTY).1, b"selected");
    serving.owner.lose(Board::Clipboard);
    assert_eq!(serving.owner.text(Board::Clipboard), None);
    assert_eq!(serving.owner.text(Board::Primary), Some("selected"));
    assert_eq!(serving.ask((ATOMS.clipboard, UTF8), PROPERTY), NONE);
}

#[test]
fn several_conversions_are_answered_and_the_refused_ones_marked() {
    let mut serving = Serving::new("t");
    let pairs = [UTF8, 201, PNG, 202, ATOMS.multiple, 203];
    let list = Fake::bytes(Value::Words(&pairs));
    serving.server.properties.insert((REQUESTOR, PROPERTY), (ATOMS.atom_pair, list));
    let multiple = (ATOMS.clipboard, ATOMS.multiple);
    assert_eq!(serving.ask(multiple, PROPERTY), PROPERTY);
    assert_eq!(serving.at(201), (UTF8, b"t".into()));
    let left = Fake::bytes(Value::Words(&[UTF8, 201, NONE, 202, NONE, 203]));
    assert_eq!(serving.at(PROPERTY), (ATOMS.atom_pair, left));
    assert_eq!(serving.ask(multiple, NONE), NONE);
    let long = Fake::bytes(Value::Words(&[UTF8; 2 * MAX_CONVERSIONS + 2]));
    serving.server.properties.insert((REQUESTOR, PROPERTY), (ATOMS.atom_pair, long));
    assert_eq!(serving.ask(multiple, PROPERTY), NONE);
}

#[test]
fn a_long_text_goes_in_parts_even_when_replaced_meanwhile() {
    let text = "x".repeat(PART_BYTES * 2 + 10);
    let mut serving = Serving::new(&text);
    serving.ask((ATOMS.clipboard, UTF8), PROPERTY);
    let size = u32::try_from(text.len()).unwrap();
    assert_eq!(serving.at(PROPERTY), (ATOMS.incr, Fake::bytes(Value::Words(&[size]))));
    serving.take(PROPERTY);
    serving.owner.hold(Board::Clipboard, "new", 9);
    let mut read = Vec::new();
    loop {
        assert_eq!(serving.at(PROPERTY).0, UTF8);
        let part = serving.take(PROPERTY);
        if part.is_empty() {
            break;
        }
        assert!(part.len() <= PART_BYTES);
        read.extend(part);
    }
    assert_eq!(read, text.as_bytes());
    assert_eq!(serving.owner.deadline(), None, "no timer at rest");
    assert_eq!(serving.server.followed, [NONE; 0]);
}

/// Requestors that never read cost a bounded number of transfers for a bounded time.
#[test]
fn requestors_that_stop_reading_are_dropped() {
    let mut serving = Serving::new(&"x".repeat(PART_BYTES + 1));
    let ask = (ATOMS.clipboard, UTF8);
    let first = PROPERTY;
    let last = first + u32::try_from(MAX_SENDS).unwrap();
    assert!((first..last).all(|property| serving.ask(ask, property) == property));
    assert_eq!(serving.ask(ask, last), NONE, "one too many");
    assert_eq!(serving.ask(ask, first), first, "asked again: started over, not one more");
    let start = serving.now;
    serving.now += SEND_TIMEOUT / 2;
    serving.take(first);
    serving.owner.expire(&mut serving.server, start + SEND_TIMEOUT);
    assert_eq!(serving.owner.sending.len(), 1, "the one that reads goes on");
    assert_eq!(serving.owner.deadline(), Some(serving.now + SEND_TIMEOUT));
    serving.owner.expire(&mut serving.server, serving.now + SEND_TIMEOUT);
    assert_eq!(serving.owner.deadline(), None);
    assert_eq!(serving.server.followed, [NONE; 0]);
}
