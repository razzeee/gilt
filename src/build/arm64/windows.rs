use super::{ALWAYS, Code, EQ, HI, LO, LS, NE};
use gilt::syntax::Type;

pub(in crate::build) fn windows_console(
    ty: Type,
    constant: Option<u64>,
    iat: u32,
    format: u32,
) -> Result<Vec<u8>, &'static str> {
    const NUMBER: u32 = 19;
    const ARGUMENT: u32 = 20;
    const TOKEN: u32 = 21;
    const TEN: u32 = 22;
    let mut code = Code::default();
    let call = |code: &mut Code, slot: u32| {
        let delta = iat / 4 + slot * 2 - code.words.len() as u32;
        code.words.push(0x58000010 | delta << 5);
        code.words.push(0xd63f0200);
    };
    code.mov(TEN, 10);
    code.label("entry");
    code.mov(ARGUMENT, 0);
    code.label("number");
    code.mov(NUMBER, 0);
    code.mov(TOKEN, 0);
    code.label("read");
    call(&mut code, 0);
    code.words.push(0x3100041f);
    code.branch(EQ, "delimiter");
    code.cmp(0, 32);
    code.branch(EQ, "delimiter");
    code.cmp(0, 9);
    code.branch(LO, "error");
    code.cmp(0, 13);
    code.branch(LS, "delimiter");
    code.cmp(0, 43);
    code.branch(NE, "digit");
    code.cmp(TOKEN, 0);
    code.branch(NE, "error");
    code.mov(TOKEN, 1);
    code.branch(ALWAYS, "read");
    code.label("digit");
    code.sub(0, 0, 48);
    code.cmp(0, 9);
    code.branch(HI, "error");
    code.words.push(0x9bd67e61);
    code.cmp(1, 0);
    code.branch(NE, "error");
    code.words.push(0x9b167e73);
    code.words.push(0xab000273);
    code.branch(2, "error");
    code.mov(TOKEN, 2);
    code.branch(ALWAYS, "read");
    code.label("delimiter");
    code.cmp(TOKEN, 1);
    code.branch(EQ, "error");
    code.branch(HI, "dispatch");
    code.words.push(0x3100041f);
    code.branch(NE, "read");
    code.cmp(ARGUMENT, 0);
    code.branch(NE, "error");
    code.mov(0, 0);
    call(&mut code, 2);
    code.label("error");
    code.mov(0, 4);
    call(&mut code, 2);
    code.label("dispatch");
    code.cmp(ARGUMENT, 0);
    code.branch(NE, "answer");
    code.cmp(NUMBER, 0);
    code.branch(NE, "error");
    code.mov(ARGUMENT, 1);
    code.branch(ALWAYS, "number");
    code.label("answer");
    if ty == Type::U8 {
        code.cmp(NUMBER, 255);
        code.branch(HI, "error");
    }
    if let Some(value) = constant {
        code.mov(1, value as u16 as u32);
        for i in 1..4 {
            let part = (value >> (16 * i)) as u16 as u32;
            code.words.push(0xf2800001 | i << 21 | part << 5);
        }
    } else {
        code.add(1, NUMBER, 0);
    }
    let delta = format / 4 - code.words.len() as u32;
    code.words.push(0x10000000 | delta << 5);
    call(&mut code, 1);
    code.words.push(0x7100001f);
    code.branch(10, "entry");
    code.branch(ALWAYS, "error");
    Ok(code
        .finish()?
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect())
}
