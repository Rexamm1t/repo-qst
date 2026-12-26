use std::cmp::Ordering;

pub fn vercmp(
    a: &str,
    b: &str
) -> Ordering {
    compare(a, b).unwrap_or_else(|| a.cmp(b))
}

fn compare(
    a: &str,
    b: &str
) -> Option<Ordering> {
    let (a_main, a_rev) = split_revision(a);
    let (b_main, b_rev) = split_revision(b);
    let ord = compare_parts(
        &parse_parts(a_main),
        &parse_parts(b_main)
    );
    if ord != Ordering::Equal {
        return Some(ord);
    }
    Some(a_rev.cmp(&b_rev))
}

fn split_revision(
    v: &str
) -> (&str, u64) {
    if let Some((head, rev)) = v.rsplit_once("-r") {
        if let Ok(n) = rev.parse::<u64>() {
            return (head, n);
        }
    }
    (v, 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    Num(u64),
    Alpha,
    Beta,
    Pre,
    Rc,
    P
}

fn rank(t: Tok) -> (u8, u64) {
    match t {
        Tok::Alpha => (0, 0),
        Tok::Beta  => (1, 0),
        Tok::Pre   => (2, 0),
        Tok::Rc    => (3, 0),
        Tok::Num(n) => (4, n),
        Tok::P     => (5, 0)
    }
}

fn parse_parts(
    v: &str
) -> Vec<Vec<Tok>> {
    v.split('.')
        .map(parse_component)
        .collect()
}

fn parse_component(
    c: &str
) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut buf = String::new();
    let mut chars = c.chars().peekable();

    while let Some(&ch) = chars.peek() {
        if ch.is_ascii_digit() {
            buf.push(ch);
            chars.next();
        } else if ch == '_' {
            flush_num(&mut buf, &mut toks);
            chars.next();
            let mut suf = String::new();
            while let Some(&sc) = chars.peek() {
                if sc.is_ascii_alphabetic() {
                    suf.push(sc);
                    chars.next();
                } else {
                    break;
                }
            }
            toks.push(match suf.as_str() {
                "alpha" => Tok::Alpha,
                "beta"  => Tok::Beta,
                "pre"   => Tok::Pre,
                "rc"    => Tok::Rc,
                "p"     => Tok::P,
                _       => Tok::Pre
            });
        } else if ch.is_ascii_alphabetic() {
            flush_num(&mut buf, &mut toks);
            while chars
                .peek()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
            {
                chars.next();
            }
            toks.push(Tok::Pre);
        } else {
            chars.next();
        }
    }
    flush_num(&mut buf, &mut toks);
    toks
}

fn flush_num(
    buf: &mut String,
    toks: &mut Vec<Tok>
) {
    if !buf.is_empty() {
        if let Ok(n) = buf.parse::<u64>() {
            toks.push(Tok::Num(n));
        }
        buf.clear();
    }
}

fn compare_parts(
    a: &[Vec<Tok>],
    b: &[Vec<Tok>]
) -> Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        let at = a.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
        let bt = b.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
        let ord = compare_toks(at, bt);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    Ordering::Equal
}

fn compare_toks(
    a: &[Tok],
    b: &[Tok]
) -> Ordering {
    let common = a.len().min(b.len());
    for i in 0..common {
        let ord = rank(a[i]).cmp(&rank(b[i]));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    if a.len() == b.len() {
        return Ordering::Equal;
    }
    let a_longer = a.len() > b.len();
    let extra = if a_longer {
        &a[b.len()..]
    } else {
        &b[a.len()..]
    };
    let is_pre = matches!(
        extra[0],
        Tok::Alpha | Tok::Beta | Tok::Pre | Tok::Rc
    );
    if is_pre {
        if a_longer {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    } else {
        if a_longer {
            Ordering::Greater
        } else {
            Ordering::Less
        }
    }
}
