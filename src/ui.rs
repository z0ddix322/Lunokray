//! Device independent recording context. All coordinates in logical 96-DPI pixels.
#![allow(clippy::too_many_arguments)]
use std::sync::Arc;
pub const WHITE: u32 = 0xfff6f6fa;
pub const GREY: u32 = 0xffadaebb;
pub const INK: u32 = 0xff0b0b10;
pub const CARD: u32 = 0xff1d1d23;
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub bgra: Arc<[u8]>,
}
impl Image {
    pub fn new(w: u32, h: u32, pixels: Vec<u8>) -> Self {
        Self {
            w,
            h,
            bgra: pixels.into(),
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Alarm {
    Timer,
    Calendar(chrono::NaiveDate),
}
impl Alarm {
    pub fn source(self) -> &'static str {
        match self {
            Self::Timer => "Таймер",
            Self::Calendar(_) => "Календарь",
        }
    }
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Context(crate::contextual::Choice),
    Alarm(Alarm, String),
    Open(&'static str),
    Close,
    Toast(String),
    Focus(String),
    Copy(String),
    Launch(String, String),
    AppVolume(u32, i32),
    Refresh,
    FilePicker,
    Caret(usize),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Click,
    Right,
    Middle,
    Wheel(i32),
    Down,
    Drag,
    Up,
    Change(String),
    Key(u32, bool, bool),
}
#[derive(Clone, Debug)]
pub struct Event {
    pub id: String,
    pub kind: Kind,
    pub x: f32,
    pub y: f32,
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}
#[derive(Clone, PartialEq)]
pub enum Draw {
    Box(Rect, f32, u32),
    Text(Rect, String, f32, u32, u16, bool, bool),
    Arc(f32, f32, f32, f32, f32, f32, u32),
    Line(f32, f32, f32, f32, f32, u32),
    Art(Rect, f32, Image, bool),
    Underlay(Rect, Image, f32),
    AppIcon(Rect, Image, Option<(f32, f32)>),
    Gradient(Rect, f32, u32, u32),
    Field(Rect, String, String, String, bool),
}
#[derive(Clone)]
pub struct Hit {
    pub id: String,
    pub rect: Rect,
    pub tip: String,
}
pub struct Ui {
    pub ops: Vec<Draw>,
    pub hits: Vec<Hit>,
    pub accent: u32,
    pub focus: String,
    pub hover: String,
    pub pressed: String,
    pub time: f64,
    pub motion: bool,
    pub calm: bool,
    pub width: f32,
    pub height: f32,
}
impl Ui {
    pub fn append(&mut self, mut child: Ui, x: f32, y: f32) {
        let shift = |r: &mut Rect| {
            r.x += x;
            r.y += y;
        };
        for h in &mut child.hits {
            shift(&mut h.rect)
        }
        for op in &mut child.ops {
            match op {
                Draw::Box(r, ..)
                | Draw::Text(r, ..)
                | Draw::Art(r, ..)
                | Draw::Underlay(r, ..)
                | Draw::AppIcon(r, ..)
                | Draw::Gradient(r, ..)
                | Draw::Field(r, ..) => shift(r),
                Draw::Arc(cx, cy, ..) => {
                    *cx += x;
                    *cy += y;
                }
                Draw::Line(a, b, c, d, ..) => {
                    *a += x;
                    *b += y;
                    *c += x;
                    *d += y;
                }
            }
        }
        self.hits.extend(child.hits);
        self.ops.extend(child.ops);
    }
    pub fn new(w: f32, h: f32, accent: u32) -> Self {
        Self {
            ops: Vec::new(),
            hits: Vec::new(),
            accent,
            focus: String::new(),
            hover: String::new(),
            pressed: String::new(),
            time: 0.0,
            motion: true,
            calm: false,
            width: w,
            height: h,
        }
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32) {
        self.ops.push(Draw::Box(Rect::new(x, y, w, h), r, c));
    }
    pub fn gradient(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: u32, bottom: u32) {
        self.ops
            .push(Draw::Gradient(Rect::new(x, y, w, h), r, top, bottom));
    }
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        size: f32,
        c: u32,
        weight: u16,
    ) {
        self.raw_text(x, y, w, h, crate::i18n::tr(s), size, c, weight);
    }
    pub fn raw_text(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        size: f32,
        c: u32,
        weight: u16,
    ) {
        self.ops.push(Draw::Text(
            Rect::new(x, y, w, h),
            s.to_string(),
            size,
            c,
            weight,
            false,
            false,
        ));
    }
    pub fn center(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        size: f32,
        c: u32,
        weight: u16,
    ) {
        self.raw_center(x, y, w, h, crate::i18n::tr(s), size, c, weight);
    }
    pub fn raw_center(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        size: f32,
        c: u32,
        weight: u16,
    ) {
        self.ops.push(Draw::Text(
            Rect::new(x, y, w, h),
            s.to_string(),
            size,
            c,
            weight,
            true,
            false,
        ));
    }
    pub fn icon(&mut self, x: f32, y: f32, w: f32, h: f32, s: &str, size: f32, c: u32) {
        self.ops.push(Draw::Text(
            Rect::new(x, y, w, h),
            s.to_string(),
            size,
            c,
            400,
            true,
            true,
        ));
    }
    pub fn app_icon(&mut self, x: f32, y: f32, side: f32, i: &Image) {
        self.ops
            .push(Draw::AppIcon(Rect::new(x, y, side, side), i.clone(), None));
    }
    pub fn zoom_icon(&mut self, r: Rect, image: &Image, endpoints: (f32, f32)) {
        self.ops
            .push(Draw::AppIcon(r, image.clone(), Some(endpoints)));
    }
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, i: &Image) {
        self.ops
            .push(Draw::Art(Rect::new(x, y, w, h), r, i.clone(), false));
    }
    pub fn thumbnail(&mut self, x: f32, y: f32, side: f32, radius: f32, image: &Image) {
        self.ops.push(Draw::Art(
            Rect::new(x, y, side, side),
            radius,
            image.clone(),
            true,
        ));
    }
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, stroke: f32, c: u32) {
        self.ops.push(Draw::Arc(cx, cy, r, start, sweep, stroke, c));
    }
    pub fn line(&mut self, x: f32, y: f32, x2: f32, y2: f32, t: f32, c: u32) {
        self.ops.push(Draw::Line(x, y, x2, y2, t, c));
    }

    pub fn hit(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32, tip: &str) -> bool {
        self.raw_hit(id, x, y, w, h, crate::i18n::tr(tip))
    }
    pub fn raw_hit(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32, tip: &str) -> bool {
        self.hits.push(Hit {
            id: id.into(),
            rect: Rect::new(x, y, w, h),
            tip: tip.into(),
        });
        self.hover == id
    }
    pub fn button(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32, r: f32, tip: &str) -> bool {
        self.raw_button(id, x, y, w, h, r, crate::i18n::tr(tip))
    }
    pub fn raw_button(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        tip: &str,
    ) -> bool {
        let over = self.raw_hit(id, x, y, w, h, tip);
        if self.pressed == id || over {
            self.rect(
                x,
                y,
                w,
                h,
                r,
                if self.pressed == id {
                    0x2dffffff
                } else {
                    0x18ffffff
                },
            );
        }
        over
    }
    pub fn field(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        value: &str,
        placeholder: &str,
        multiline: bool,
    ) {
        self.hit(id, x, y, w, h, "");
        self.ops.push(Draw::Field(
            Rect::new(x, y, w, h),
            id.into(),
            value.into(),
            crate::i18n::tr(placeholder).into(),
            multiline,
        ));
    }
}
