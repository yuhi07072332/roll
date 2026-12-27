#![allow(dead_code, unused_imports)]

use std::{
    cell::{Ref, RefCell, RefMut},
    cmp,
    collections::VecDeque,
    rc::Rc,
};

use crate::buffer::Buffer;
use render::DisplayLine;

mod render;

pub type SharedBuffer = Rc<RefCell<Buffer>>;

pub enum LineWrap {
    Disabled,
    HardWrap,
    SoftWrap,
}
pub struct WindowConfig {
    pub line_numbers: bool,
    pub wrap: LineWrap,
}

pub struct Window {
    buffer: SharedBuffer,
    config: WindowConfig,
    message: String,

    width: u32,
    height: u32,

    offset: usize,

    rendered: VecDeque<DisplayLine>,
}

pub enum ScrollOp {
    Up(usize),
    Down(usize),
    Left(usize),
    Right(usize),
    PageUp,
    PageDown,
    LineBegin,
    LineEnd,
    ColBegin,
    ColEnd,
}

impl Window {
    pub fn new(buffer: Buffer, config: WindowConfig) -> Self {
        let buffer = Rc::new(RefCell::new(buffer));
        let message = buffer.borrow().source_name().to_owned();

        Self {
            buffer,
            config,
            message,
            width: 0,
            height: 0,
            offset: 0,
            rendered: VecDeque::new(),
        }
    }

    pub fn buffer(&self) -> Ref<Buffer> { self.buffer.borrow() }
    pub fn buffer_mut(&self) -> RefMut<Buffer> { self.buffer.borrow_mut() }

    pub fn config(&mut self) -> &mut WindowConfig { &mut self.config }

    pub fn width(&self) -> u32 { self.width }
    pub fn height(&self) -> u32 { self.height }

    pub fn set_size(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    pub fn scroll(&mut self, op: ScrollOp) {
        let line_numbers = self.config.line_numbers;
        let buffer = self.buffer_mut();

        match op {
            ScrollOp::Up(n) if line_numbers => {}
            ScrollOp::Up(n) => {}
            ScrollOp::PageUp => {}
            ScrollOp::Down(n) if line_numbers => todo!(),
            ScrollOp::Down(n) => todo!(),
            ScrollOp::PageDown => {}
            ScrollOp::Left(n) => {
                todo!()
            }
            ScrollOp::Right(n) => todo!(),

            ScrollOp::LineBegin if line_numbers => {}
            ScrollOp::LineBegin => {}

            ScrollOp::LineEnd if line_numbers => {
                todo!()
            }

            ScrollOp::LineEnd => {
                todo!()
            }

            ScrollOp::ColBegin => {
                todo!()
            }
            ScrollOp::ColEnd => {
                todo!()
            }
        }
    }
}
