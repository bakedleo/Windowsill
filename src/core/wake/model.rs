//! Runs a microWakeWord model: a small TensorFlow Lite file with 8-bit numbers that keeps a memory of what it heard.
//!
//! Only what those models are made of is here. Everything is checked while the file is read, so that a file that is
//! something else is refused then, not later.

use std::collections::HashMap;

/// The parts of the file (a FlatBuffer) that are read: every place may be wrong, so every read may fail.
#[derive(Clone, Copy)]
struct Table<'a> {
    b: &'a [u8],
    at: usize,
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

impl<'a> Table<'a> {
    fn root(b: &'a [u8]) -> Option<Table<'a>> {
        (b.get(4..8)? == b"TFL3").then_some(())?;
        Some(Table { b, at: u32_at(b, 0)? as usize })
    }
    /// Where a field is; None when it is not written down.
    fn field(&self, i: usize) -> Option<usize> {
        let back = u32_at(self.b, self.at)? as i32;
        let v = usize::try_from(self.at as i64 - back as i64).ok()?;
        let off = 4 + 2 * i;
        (off < u16_at(self.b, v)?).then_some(())?;
        match u16_at(self.b, v + off)? {
            0 => None,
            o => Some(self.at + o),
        }
    }
    fn int(&self, i: usize, or: i32) -> Option<i32> {
        self.field(i).map_or(Some(or), |a| u32_at(self.b, a).map(|v| v as i32))
    }
    fn byte(&self, i: usize) -> Option<u8> {
        self.field(i).map_or(Some(0), |a| self.b.get(a).copied())
    }
    /// Where the things of a list start, and how many there are.
    fn list(&self, i: usize) -> Option<(usize, usize)> {
        let Some(a) = self.field(i) else {
            return Some((0, 0));
        };
        let at = a + u32_at(self.b, a)? as usize;
        Some((at + 4, u32_at(self.b, at)? as usize))
    }
    fn bytes(&self, i: usize) -> Option<&'a [u8]> {
        let (at, n) = self.list(i)?;
        self.b.get(at..at.checked_add(n)?)
    }
    /// A list of numbers of `size` bytes, of which the first 4 count.
    fn numbers(&self, i: usize, size: usize) -> Option<Vec<u32>> {
        let (at, n) = self.list(i)?;
        (n <= self.b.len()).then_some(())?;
        (0..n).map(|k| u32_at(self.b, at + k * size)).collect()
    }
    fn ints(&self, i: usize) -> Option<Vec<i32>> {
        Some(self.numbers(i, 4)?.into_iter().map(|v| v as i32).collect())
    }
    fn table(&self, i: usize) -> Option<Table<'a>> {
        let a = self.field(i)?;
        Some(Table { b: self.b, at: a + u32_at(self.b, a)? as usize })
    }
    fn tables(&self, i: usize) -> Option<Vec<Table<'a>>> {
        let (at, n) = self.list(i)?;
        (n <= self.b.len()).then_some(())?;
        (0..n).map(|k| Some(Table { b: self.b, at: at + 4 * k + u32_at(self.b, at + 4 * k)? as usize })).collect()
    }
}

const INT32: u8 = 2;
const UINT8: u8 = 3;
const INT8: u8 = 9;

/// What is known about one value of the model.
#[derive(Clone, Default)]
struct Kind {
    /// Always four: batch, height, width, channels.
    shape: [usize; 4],
    unsigned: bool,
    scales: Vec<f32>,
    zero: i32,
    /// The numbers of a constant.
    bytes: Vec<i8>,
    ints: Vec<i32>,
}

impl Kind {
    fn len(&self) -> usize {
        self.shape.iter().product()
    }
    fn scale(&self) -> Option<f32> {
        self.scales.first().copied().filter(|s| *s > 0.0)
    }
}

/// How a sum goes back into 8 bits.
#[derive(Clone, Debug)]
struct Out {
    /// One for each channel.
    scales: Vec<f32>,
    zero: i32,
    low: i32,
    high: i32,
}

impl Out {
    fn put(&self, sum: i32, channel: usize) -> i8 {
        let v = (sum as f32 * self.scales[channel]).round_ties_even() as i32;
        v.saturating_add(self.zero).clamp(self.low, self.high) as i8
    }
}

/// A step of the model, with everything about it worked out.
enum Step {
    /// Copies the parts of the inputs one after another.
    Join {
        from: Vec<(usize, usize)>,
        to: usize,
        times: usize,
    },
    /// Every run of `len` numbers, `step` apart.
    Cut {
        from: usize,
        to: usize,
        start: usize,
        len: usize,
        step: usize,
        times: usize,
    },
    Conv {
        from: usize,
        to: usize,
        w: usize,
        bias: Vec<i32>,
        zero: i32,
        out: Out,
        stride: usize,
    },
    Depth {
        from: usize,
        to: usize,
        w: usize,
        bias: Vec<i32>,
        zero: i32,
        out: Out,
        stride: usize,
    },
    /// Through a table: for functions of one number.
    Look {
        from: usize,
        to: usize,
        table: Box<[i8; 256]>,
    },
    Read {
        memory: usize,
        to: usize,
    },
    Write {
        memory: usize,
        from: usize,
    },
}

pub struct Model {
    kinds: Vec<Kind>,
    steps: Vec<Step>,
    values: Vec<Vec<i8>>,
    /// The memory: how it begins, and how it is now.
    fresh: Vec<Vec<i8>>,
    memory: Vec<Vec<i8>>,
    input: usize,
    output: usize,
}

fn kinds(graph: &Table, buffers: &[Table]) -> Option<Vec<Kind>> {
    let kind = |t: &Table| {
        let dims = t.ints(0)?;
        let ty = t.byte(1)?;
        let mut shape = [1usize; 4];
        // (a value with fewer sides has its channels last, too)
        (dims.len() <= 4).then_some(())?;
        for (s, d) in shape[4 - dims.len()..].iter_mut().zip(&dims) {
            *s = usize::try_from(*d).ok().filter(|d| (1..=4096).contains(d))?;
        }
        (shape.iter().product::<usize>() <= 1 << 22).then_some(())?;
        let (scales, zeros) = match t.table(4) {
            Some(q) => (q.numbers(2, 4)?.into_iter().map(f32::from_bits).collect(), q.numbers(3, 8)?),
            None => (vec![], vec![]),
        };
        let data = buffers.get(t.int(2, 0)? as usize)?.bytes(0)?;
        let mut k = Kind { shape, unsigned: ty == UINT8, scales, zero: zeros.first().map_or(0, |z| *z as i32), ..Default::default() };
        match ty {
            INT8 => k.bytes = data.iter().map(|b| *b as i8).collect(),
            INT32 => k.ints = data.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
            _ => {}
        }
        // (a constant has all of its numbers)
        ((k.bytes.is_empty() || k.bytes.len() == k.len()) && (k.ints.is_empty() || k.ints.len() == k.len())).then_some(k)
    };
    graph.tables(0)?.iter().map(kind).collect()
}

/// What the numbers may be after the function that is part of a step.
fn limits(function: u8, scale: f32, zero: i32) -> Option<(i32, i32)> {
    let at = |v: f32| (zero + (v / scale).round() as i32).clamp(-128, 127);
    match function {
        0 => Some((-128, 127)),
        1 => Some((at(0.0), 127)),
        3 => Some((at(0.0), at(6.0))),
        _ => None,
    }
}

/// One of the four sides; they are counted from the end, too.
fn side(i: i32) -> Option<usize> {
    usize::try_from(if i < 0 { i + 4 } else { i }).ok().filter(|i| *i < 4)
}

struct Reader<'a> {
    kinds: Vec<Kind>,
    /// What each step is, by number.
    codes: Vec<i32>,
    memories: HashMap<Vec<u8>, usize>,
    /// The memory a value stands for.
    handles: HashMap<usize, usize>,
    /// How the memory begins, with what is set up once.
    fresh: Vec<Vec<i8>>,
    steps: Vec<Step>,
    graphs: Vec<Table<'a>>,
}

impl Reader<'_> {
    fn known(&self, i: Option<&i32>) -> Option<usize> {
        usize::try_from(*i?).ok().filter(|i| *i < self.kinds.len())
    }

    /// Two 8-bit values that mean the same number when they are the same. (The last digits of a scale may differ.)
    fn alike(&self, a: usize, b: usize) -> Option<()> {
        let (a, b) = (&self.kinds[a], &self.kinds[b]);
        ((a.scale()? / b.scale()? - 1.0).abs() < 1e-4 && a.zero == b.zero && a.unsigned == b.unsigned).then_some(())
    }

    /// For the steps with weights: the bias and how the sums go back.
    fn sums(&self, from: usize, w: usize, bias: Option<usize>, to: usize, function: u8) -> Option<(Vec<i32>, i32, Out)> {
        let (f, w, t) = (&self.kinds[from], &self.kinds[w], &self.kinds[to]);
        let n = t.shape[3];
        (w.bytes.len() == w.len() && w.zero == 0 && !f.unsigned && !t.unsigned).then_some(())?;
        let bias = match bias {
            Some(b) => self.kinds[b].ints.clone(),
            None => vec![0; n],
        };
        (bias.len() == n && (w.scales.len() == n || w.scales.len() == 1)).then_some(())?;
        let (fs, ts) = (f.scale()?, t.scale()?);
        let scales = (0..n).map(|i| fs * w.scales[i.min(w.scales.len() - 1)] / ts).collect();
        let (low, high) = limits(function, ts, t.zero)?;
        Some((bias, f.zero, Out { scales, zero: t.zero, low, high }))
    }

    fn table(&mut self, from: usize, to: usize, f: impl Fn(f32) -> f32) -> Option<()> {
        let (a, b) = (&self.kinds[from], &self.kinds[to]);
        (a.len() == b.len()).then_some(())?;
        let (fs, ts) = (a.scale()?, b.scale()?);
        let table = std::array::from_fn(|i| {
            let i = i as u8;
            let v = f(fs * (if a.unsigned { i as i32 } else { i as i8 as i32 } - a.zero) as f32) / ts;
            let v = v.round() as i32 + b.zero;
            if b.unsigned {
                v.clamp(0, 255) as u8 as i8
            } else {
                v.clamp(-128, 127) as i8
            }
        });
        self.steps.push(Step::Look { from, to, table: Box::new(table) });
        Some(())
    }

    fn op(&mut self, op: &Table, graph: usize) -> Option<()> {
        let code = *self.codes.get(op.int(0, 0)? as usize)?;
        let (ins, outs) = (op.ints(1)?, op.ints(2)?);
        let o = op.table(4);
        let byte = |i: usize| o.map_or(Some(0), |o| o.byte(i));
        let int = |i: usize, or: i32| o.map_or(Some(or), |o| o.int(i, or));
        let a = |i: usize| self.known(ins.get(i));
        let to = self.known(outs.first());
        match code {
            // what is done once, before the first time: gives the memory its first numbers
            129 => {
                let g = int(0, 0)? as usize;
                (g != graph && graph == 0).then_some(())?;
                let t = *self.graphs.get(g)?;
                self.once(&t)?;
            }
            // a memory: they are told apart by name
            142 => {
                let name = o?.bytes(1)?.to_vec();
                let n = self.memories.len();
                let m = *self.memories.entry(name).or_insert(n);
                self.fresh.resize(self.fresh.len().max(m + 1), vec![]);
                self.handles.insert(to?, m);
            }
            143 => {
                let (memory, to) = (*self.handles.get(&a(0)?)?, to?);
                (self.fresh[memory].len() == self.kinds[to].len()).then_some(())?;
                self.steps.push(Step::Read { memory, to });
            }
            144 => {
                let (memory, from) = (*self.handles.get(&a(0)?)?, a(1)?);
                (self.fresh[memory].len() == self.kinds[from].len()).then_some(())?;
                self.steps.push(Step::Write { memory, from });
            }
            // another shape for the same numbers
            22 => {
                let (from, to) = (a(0)?, to?);
                self.alike(from, to)?;
                let len = self.kinds[from].len();
                (self.kinds[to].len() == len).then_some(())?;
                self.steps.push(Step::Join { from: vec![(from, len)], to, times: 1 });
            }
            2 => {
                let to = to?;
                let from: Vec<usize> = (0..ins.len()).map(a).collect::<Option<_>>()?;
                (byte(1)? == 0 && !from.is_empty()).then_some(())?;
                let sides = self.kinds[to].shape;
                let axis = side(int(0, 0)?)?;
                let mut sum = 0;
                for f in &from {
                    self.alike(*f, to)?;
                    let s = self.kinds[*f].shape;
                    (0..4).all(|i| i == axis || s[i] == sides[i]).then_some(())?;
                    sum += s[axis];
                }
                (sum == sides[axis]).then_some(())?;
                let times = sides[..axis].iter().product();
                let from = from.into_iter().map(|f| (f, self.kinds[f].len() / times)).collect();
                self.steps.push(Step::Join { from, to, times });
            }
            // a part of the numbers, along one side
            45 => {
                let (from, to) = (a(0)?, to?);
                self.alike(from, to)?;
                let begin = self.kinds[a(1)?].ints.clone();
                let steps = &self.kinds[a(3)?].ints;
                (steps.iter().all(|s| *s == 1) && begin.len() == 4 && [2, 3, 4].iter().all(|i| int(*i, 0) == Some(0))).then_some(())?;
                let (f, t) = (self.kinds[from].shape, self.kinds[to].shape);
                let mask = int(0, 0)?;
                let start = |i: usize| if mask >> i & 1 == 1 { 0 } else { begin[i] as i64 + if begin[i] < 0 { f[i] as i64 } else { 0 } };
                let mut axes = (0..4).filter(|i| f[*i] != t[*i]);
                let axis = axes.next().unwrap_or(1);
                axes.next().is_none().then_some(())?;
                (0..4).all(|i| i == axis || start(i) == 0).then_some(())?;
                let at = usize::try_from(start(axis)).ok()?;
                (at + t[axis] <= f[axis]).then_some(())?;
                let inner: usize = f[axis + 1..].iter().product();
                self.steps.push(Step::Cut { from, to, start: at * inner, len: t[axis] * inner, step: f[axis] * inner, times: f[..axis].iter().product() });
            }
            102 => {
                let from = a(0)?;
                let sizes = self.kinds[a(1)?].ints.clone();
                let axis = *self.kinds[a(2)?].ints.first()?;
                let axis = side(axis)?;
                let f = self.kinds[from].shape;
                let inner: usize = f[axis + 1..].iter().product();
                let (step, times) = (f[axis] * inner, f[..axis].iter().product());
                (sizes.len() == outs.len()).then_some(())?;
                let mut start = 0;
                for i in 0..outs.len() {
                    let to = self.known(outs.get(i))?;
                    self.alike(from, to)?;
                    let t = self.kinds[to].shape;
                    (0..4).all(|k| k == axis || t[k] == f[k]).then_some(())?;
                    self.steps.push(Step::Cut { from, to, start, len: t[axis] * inner, step, times });
                    start += t[axis] * inner;
                }
                (start == step).then_some(())?;
            }
            // CONV_2D: over the time (the height); the rest is one wide
            3 => {
                let (from, w, to) = (a(0)?, a(1)?, to?);
                let (f, k, t) = (self.kinds[from].shape, self.kinds[w].shape, self.kinds[to].shape);
                let stride = int(2, 0)? as usize;
                let plain = byte(0)? == 1 || k[1] == 1 && stride == 1;
                (plain && int(4, 1)? == 1 && int(5, 1)? == 1 && stride > 0).then_some(())?;
                (f[0] == 1 && f[2] == 1 && k[2] == 1 && t[2] == 1 && k[3] == f[3] && k[0] == t[3]).then_some(())?;
                (f[1] >= k[1] && t[1] == (f[1] - k[1]) / stride + 1).then_some(())?;
                let (bias, zero, out) = self.sums(from, w, a(2), to, byte(3)?)?;
                self.steps.push(Step::Conv { from, to, w, bias, zero, out, stride });
            }
            // DEPTHWISE_CONV_2D: the same, for each channel by itself
            4 => {
                let (from, w, to) = (a(0)?, a(1)?, to?);
                let (f, k, t) = (self.kinds[from].shape, self.kinds[w].shape, self.kinds[to].shape);
                let stride = int(2, 0)? as usize;
                let plain = byte(0)? == 1 || k[1] == 1 && stride == 1;
                (plain && int(3, 0)? == 1 && int(5, 1)? == 1 && int(6, 1)? == 1 && stride > 0).then_some(())?;
                (f[0] == 1 && f[2] == 1 && k[0] == 1 && k[2] == 1 && t[2] == 1 && k[3] == f[3] && t[3] == f[3]).then_some(())?;
                (f[1] >= k[1] && t[1] == (f[1] - k[1]) / stride + 1).then_some(())?;
                let (bias, zero, out) = self.sums(from, w, a(2), to, byte(4)?)?;
                self.steps.push(Step::Depth { from, to, w, bias, zero, out, stride });
            }
            // FULLY_CONNECTED: every number of the input for every number of the output
            9 => {
                let (from, w, to) = (a(0)?, a(1)?, to?);
                let (n, k) = (self.kinds[from].len(), self.kinds[w].shape);
                (byte(1)? == 0 && k[3] == n && k[2] == self.kinds[to].len() && k[2] == self.kinds[to].shape[3]).then_some(())?;
                let (bias, zero, out) = self.sums(from, w, a(2), to, byte(0)?)?;
                self.steps.push(Step::Conv { from, to, w, bias, zero, out, stride: 1 });
            }
            14 => self.table(a(0)?, to?, |v| 1.0 / (1.0 + (-v).exp()))?,
            114 => self.table(a(0)?, to?, |v| v)?,
            _ => return None,
        }
        Some(())
    }

    /// The graph that gives the memory its first numbers.
    fn once(&mut self, graph: &Table) -> Option<()> {
        let buffers = Table::root(graph.b)?.tables(4)?;
        let kinds = kinds(graph, &buffers)?;
        let mut names = HashMap::new();
        for op in graph.tables(3)? {
            let (ins, outs) = (op.ints(1)?, op.ints(2)?);
            match *self.codes.get(op.int(0, 0)? as usize)? {
                142 => {
                    names.insert(*outs.first()?, op.table(4)?.bytes(1)?.to_vec());
                }
                144 => {
                    let n = self.memories.len();
                    let m = *self.memories.entry(names.get(ins.first()?)?.clone()).or_insert(n);
                    let first = &kinds.get(usize::try_from(*ins.get(1)?).ok()?)?.bytes;
                    (!first.is_empty()).then_some(())?;
                    self.fresh.resize(self.fresh.len().max(m + 1), vec![]);
                    self.fresh[m] = first.clone();
                }
                _ => return None,
            }
        }
        Some(())
    }
}

fn dot(a: &[i8], w: &[i8], zero: i32) -> i32 {
    a.iter().zip(w).map(|(a, w)| (*a as i32 - zero) * *w as i32).sum()
}

impl Model {
    /// None when the file is not a model of this kind.
    pub fn read(file: &[u8]) -> Option<Model> {
        let root = Table::root(file)?;
        let codes = root.tables(1)?.iter().map(|c| Some(c.int(3, 0)?.max(c.byte(0)? as i32))).collect::<Option<_>>()?;
        let graphs = root.tables(2)?;
        let main = *graphs.first()?;
        let kinds = kinds(&main, &root.tables(4)?)?;
        let mut r = Reader { kinds, codes, memories: HashMap::new(), handles: HashMap::new(), fresh: vec![], steps: vec![], graphs };
        for op in main.tables(3)? {
            r.op(&op, 0)?;
        }
        let (input, output) = (r.known(main.ints(1)?.first())?, r.known(main.ints(2)?.first())?);
        let (i, o) = (&r.kinds[input], &r.kinds[output]);
        (!i.unsigned && i.scale().is_some() && i.shape[3] == super::features::COUNT && o.len() == 1 && o.scale().is_some()).then_some(())?;
        let values = r.kinds.iter().map(|k| if k.bytes.is_empty() { vec![0; k.len()] } else { k.bytes.clone() }).collect();
        Some(Model { values, memory: r.fresh.clone(), fresh: r.fresh, steps: r.steps, kinds: r.kinds, input, output })
    }

    /// How many steps of 10 ms it takes in at a time.
    pub fn steps(&self) -> usize {
        self.kinds[self.input].len() / super::features::COUNT
    }

    /// Forgets what it heard.
    pub fn reset(&mut self) {
        self.memory.clone_from(&self.fresh);
    }

    /// How sure it is that the words were just said, 0 to 1. `heard` are the numbers of `steps()` steps.
    pub fn run(&mut self, heard: &[u16]) -> f32 {
        let k = &self.kinds[self.input];
        let scale = k.scales[0];
        for (v, h) in self.values[self.input].iter_mut().zip(heard) {
            // (the models were trained with numbers from 0 to 26)
            *v = ((*h as f32 / 25.6 / scale).round_ties_even() as i32 + k.zero).clamp(-128, 127) as i8;
        }
        for s in &self.steps {
            s.run(&mut self.values, &mut self.memory, &self.kinds);
        }
        let k = &self.kinds[self.output];
        let v = self.values[self.output][0];
        (if k.unsigned { v as u8 as i32 } else { v as i32 } - k.zero) as f32 * k.scales[0]
    }
}

impl Step {
    fn run(&self, values: &mut [Vec<i8>], memory: &mut [Vec<i8>], kinds: &[Kind]) {
        // (the output is taken out for the time of the step: no step writes what it reads)
        let mut with = |to: usize, f: &mut dyn FnMut(&[Vec<i8>], &mut [i8])| {
            let mut out = std::mem::take(&mut values[to]);
            f(values, &mut out);
            values[to] = out;
        };
        match self {
            Step::Join { from, to, times } => with(*to, &mut |v, out| {
                let mut at = 0;
                for i in 0..*times {
                    for (f, len) in from {
                        out[at..at + len].copy_from_slice(&v[*f][i * len..(i + 1) * len]);
                        at += len;
                    }
                }
            }),
            Step::Cut { from, to, start, len, step, times } => with(*to, &mut |v, out| {
                for i in 0..*times {
                    let at = i * step + start;
                    out[i * len..(i + 1) * len].copy_from_slice(&v[*from][at..at + len]);
                }
            }),
            Step::Conv { from, to, w, bias, zero, out: o, stride } => with(*to, &mut |v, out| {
                let n = bias.len();
                let size = v[*w].len() / n;
                let wide = kinds[*from].shape[3];
                for (t, row) in out.chunks_exact_mut(n).enumerate() {
                    let heard = &v[*from][t * stride * wide..][..size];
                    for (c, x) in row.iter_mut().enumerate() {
                        *x = o.put(bias[c].wrapping_add(dot(heard, &v[*w][c * size..(c + 1) * size], *zero)), c);
                    }
                }
            }),
            Step::Depth { from, to, w, bias, zero, out: o, stride } => with(*to, &mut |v, out| {
                let n = bias.len();
                let mut sums = vec![0i32; n];
                for (t, row) in out.chunks_exact_mut(n).enumerate() {
                    sums.copy_from_slice(bias);
                    for (heard, w) in v[*from][t * stride * n..].chunks_exact(n).zip(v[*w].chunks_exact(n)) {
                        for ((s, h), w) in sums.iter_mut().zip(heard).zip(w) {
                            *s = s.wrapping_add((*h as i32 - zero) * *w as i32);
                        }
                    }
                    for (c, x) in row.iter_mut().enumerate() {
                        *x = o.put(sums[c], c);
                    }
                }
            }),
            Step::Look { from, to, table } => with(*to, &mut |v, out| {
                for (x, h) in out.iter_mut().zip(&v[*from]) {
                    *x = table[*h as u8 as usize];
                }
            }),
            Step::Read { memory: m, to } => values[*to].copy_from_slice(&memory[*m]),
            Step::Write { memory: m, from } => memory[*m].copy_from_slice(&values[*from]),
        }
    }
}
