pub struct Pipe;

impl Pipe {
    pub fn drain(&self) -> u8 {
        3
    }
}

pub fn run(pipe: impl Fn() -> Pipe) -> u8 {
    pipe().drain()
}
