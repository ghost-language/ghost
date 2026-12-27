//! Makes machine code from a chunk and what was seen of it.
//!
//! The code follows the instructions one by one. For each register it knows, at each point,
//! which kinds of value can be in it and where the value is: in the machine's memory, in a
//! register of the processor, or both. Those that are only in the processor are written when somebody else
//! could look at them.
//!
//! What is known where two ways meet is what holds for both. For a loop that is only known
//! once its end has been reached, so code is made again until it no longer changes, which
//! nearly always is the second time.

mod steps;

use super::live::{self, Live, Next};
use super::seen::{RAN, Seen};
use super::worker::{self, Done, Job, Worker};
use super::{Entry, GAVE_UP, Machine};
use crate::bytecode::{Chunk, Op, Reg};
use crate::class::Class;
use crate::heap::{BODY, Heap};
use crate::host::HostObject;
use crate::items::Items;
use crate::value::{Function, Gc, Globals, Instance, Kinds, Map, Value};
use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::types::{F64, I8, I64};
use cranelift_codegen::ir::{
    self, AbiParam, AliasRegion, AliasRegionData, Block, BlockArg, InstBuilder, MemFlagsData,
    SigRef, Signature, UserFuncName,
};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{Linkage, Module};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::mem::{ManuallyDrop, offset_of};
use std::rc::Rc;

/// What to make.
pub(super) struct Wish {
    pub function: Gc<Function>,
    pub at: u32,
    pub is_start: bool,
    pub number: u32,
    /// The kinds that registers had here before.
    pub kinds: Vec<u32>,
}

pub(super) struct Made {
    pub kinds: Vec<u32>,
    /// What the code has the address of.
    pub known: Vec<Value>,
    pub chunks: Vec<Rc<Chunk>>,
}

/// How often the types of a loop are looked for.
const MOST_PASSES: usize = 24;

/// Everything that is needed to make machine code, for the whole run of a program.
pub(super) struct Maker {
    module: ManuallyDrop<JITModule>,
    /// Where the next plan goes, and others to use after it.
    context: Box<Context>,
    #[allow(clippy::vec_box)]
    spare: Vec<Box<Context>>,
    worker: Option<Worker>,
    /// What was not left to the worker.
    finished: Vec<Done>,
    /// Whether the system has refused to run memory that a program has written to, as some do.
    pub is_refused: bool,
    builder: FunctionBuilderContext,
    places: Places,
}

impl Maker {
    /// Answers nothing if there can't be machine code here, because the processor is an
    /// unknown one or memory can't be made to run.
    pub fn new(machine: &Machine) -> Option<Maker> {
        let mut flags = settings::builder();
        let wishes = [
            ("opt_level", "speed"),
            ("is_pic", "false"),
            ("use_colocated_libcalls", "false"),
            ("enable_verifier", if cfg!(debug_assertions) { "true" } else { "false" }),
            // Windows only gives a stack more room when each page of it is touched in turn. This
            // costs nothing for a function that needs less than one.
            ("enable_probestack", "true"),
            ("probestack_strategy", "inline"),
            ("unwind_info", "false"),
        ];
        for (name, value) in wishes {
            flags.set(name, value).ok()?;
        }
        let isa = cranelift_native::builder().ok()?.finish(settings::Flags::new(flags)).ok()?;
        let names = cranelift_module::default_libcall_names();
        let places = Places::find(machine)?;
        let worker = Worker::new(isa.clone());
        let module = ManuallyDrop::new(JITModule::new(JITBuilder::with_isa(isa, names)));
        let context = Box::new(module.make_context());
        let builder = FunctionBuilderContext::new();
        let (spare, finished) = (Vec::new(), Vec::new());
        let is_refused = false;
        Some(Maker { module, context, spare, worker, finished, is_refused, builder, places })
    }

    /// Plans the code for a unit. [`take`](Self::take) has it some time later.
    pub fn make(&mut self, machine: &Machine, wish: Wish) -> Option<Made> {
        let chunk = wish.function.chunk.clone();
        let live = Live::of(&chunk)?;
        let seen = chunk.own_code.seen.borrow();
        let seen = seen.as_ref()?;
        let order = in_order(&chunk, seen, &wish)?;

        let mut loops = HashMap::new();
        let mut kinds = wish.kinds.clone();
        kinds.resize(chunk.registers, 0);
        for _ in 0..MOST_PASSES {
            self.context.func.signature = entry_signature();
            self.context.func.name = UserFuncName::user(0, wish.number);
            let builder = FunctionBuilder::new(&mut self.context.func, &mut self.builder);
            let mut making = Making::new(
                builder,
                machine,
                &self.places,
                &wish,
                &chunk,
                seen,
                &live,
                &mut loops,
                &mut kinds,
                &order,
            );
            let is_made = making.make();
            let Making { mut builder, known, chunks, is_settled, .. } = making;
            if is_made && is_settled {
                builder.seal_all_blocks();
                builder.finalize(self.module.target_config());
                self.hand_on(wish.number);
                return Some(Made { kinds, known, chunks });
            }
            drop(builder);
            self.builder = FunctionBuilderContext::new();
            self.module.clear_context(&mut self.context);
            if !is_made {
                return None;
            }
        }
        None
    }

    /// Sees to it that a plan becomes code.
    fn hand_on(&mut self, number: u32) {
        if cfg!(debug_assertions) && std::env::var_os("GHOST_SHOW_CODE").is_some() {
            eprintln!("{}", self.context.func.display());
        }
        let next = self.spare.pop().unwrap_or_else(|| Box::new(self.module.make_context()));
        let mut job = Job { number, context: std::mem::replace(&mut self.context, next) };
        if let Some(worker) = &self.worker {
            match worker.give(job) {
                Ok(()) => return,
                Err(refused) => job = refused,
            }
            self.worker = None;
        }
        self.finished.push(worker::compile(job, self.module.isa()));
    }

    /// Code that is ready to run, if there is any, with the number of its unit.
    pub fn take(&mut self) -> Option<(u32, Option<Entry>)> {
        let done = self.finished.pop().or_else(|| self.worker.as_ref()?.take())?;
        let Done { number, code, mut context } = done;
        self.module.clear_context(&mut context);
        self.spare.push(context);
        let entry = code.and_then(|(bytes, alignment)| {
            let entry = self.place(number, &bytes, alignment);
            self.is_refused |= entry.is_none();
            entry
        });
        Some((number, entry))
    }

    /// Puts code where it can run.
    fn place(&mut self, number: u32, bytes: &[u8], alignment: u64) -> Option<Entry> {
        let name = format!("unit{number}");
        let id = self.module.declare_function(&name, Linkage::Local, &entry_signature()).ok()?;
        self.module.define_function_bytes(id, alignment, bytes, &[]).ok()?;
        self.module.finalize_definitions().ok()?;
        let code = self.module.get_finalized_function(id);
        // SAFETY: it was made with the signature of an `Entry`.
        Some(unsafe { std::mem::transmute::<*const u8, Entry>(code) })
    }
}

impl Drop for Maker {
    fn drop(&mut self) {
        // SAFETY: it is taken once. The machine goes with this, so nothing runs its code.
        unsafe { ManuallyDrop::take(&mut self.module).free_memory() };
    }
}

const CALLS: CallConv = CallConv::SystemV;

fn signature(given: &[ir::Type], answers: &[ir::Type]) -> Signature {
    let mut signature = Signature::new(CALLS);
    signature.params.extend(given.iter().map(|one| AbiParam::new(*one)));
    signature.returns.extend(answers.iter().map(|one| AbiParam::new(*one)));
    signature
}

fn entry_signature() -> Signature {
    signature(&[I64, I64, I64], &[I64, I64])
}

/// How far things are inside of others, in bytes. Rust puts fields where it likes, so all of
/// them are asked for, or looked for where they are private to a type of the library.
struct Places {
    /// In the machine.
    frames_end: i32,
    stack: i32,
    stack_end: i32,
    lowest: i32,
    wrong: i32,
    returned: i32,
    marking: i32,
    /// Where the byte is that asks for attention.
    signal: usize,
    /// The first place that no call can have a frame at.
    limit: usize,
    /// In an object, from where the pointer to it points.
    chunk: i32,
    cells: i32,
    class: i32,
    host_class: i32,
    fields: i32,
    list_first: i32,
    list_len: i32,
    list_room: i32,
    allowance: i32,
    globals: i32,
    map_pairs: i32,
    map_len: i32,
}

impl Places {
    fn find(machine: &Machine) -> Option<Places> {
        // Where a vector and a boxed slice have the pointer to what is in them.
        let (mut vector, boxed) = (Vec::with_capacity(8), vec![0_u64; 3].into_boxed_slice());
        vector.extend([0_u64; 3]);
        let in_vector = place_of(&vector, vector.as_ptr().addr())?;
        let len_in_vector = place_of(&vector, vector.len())?;
        let in_box = place_of(&boxed, boxed.as_ptr().addr())?;
        let engine = offset_of!(Machine, code);
        let far = |place: usize| i32::try_from(place).ok();
        Some(Places {
            frames_end: far(offset_of!(Machine, frames))?,
            stack: far(engine + offset_of!(super::Engine, stack))?,
            stack_end: far(engine + offset_of!(super::Engine, stack_end))?,
            lowest: far(engine + offset_of!(super::Engine, lowest))?,
            wrong: far(engine + offset_of!(super::Engine, wrong))?,
            returned: far(engine + offset_of!(super::Engine, returned))?,
            marking: far(offset_of!(Machine, heap) + Heap::MARKING)?,
            signal: machine.heap.signal.as_ptr().addr(),
            limit: machine.frames.limit().addr(),
            chunk: far(BODY + offset_of!(Function, chunk))?,
            cells: far(BODY + offset_of!(Function, cells) + in_box)?,
            class: far(BODY + offset_of!(Instance, class))?,
            host_class: far(BODY + offset_of!(HostObject, class))?,
            fields: far(BODY + Instance::FIELDS)?,
            list_first: far(BODY + Items::FIRST)?,
            list_len: far(BODY + Items::LEN)?,
            list_room: far(BODY + Items::ROOM)?,
            allowance: far(offset_of!(Machine, heap) + Heap::ROOM)?,
            globals: far(BODY + Globals::VALUES + in_vector)?,
            map_pairs: far(BODY + Map::PAIRS + in_vector)?,
            map_len: far(BODY + Map::PAIRS + len_in_vector)?,
        })
    }
}

/// How far a word is inside of something, if it has it once.
fn place_of<T>(holder: &T, word: usize) -> Option<usize> {
    let count = size_of::<T>() / size_of::<usize>();
    // SAFETY: a vector and a box are nothing but words that are written.
    let words = unsafe { std::slice::from_raw_parts((&raw const *holder).cast::<usize>(), count) };
    let mut found = (0..count).filter(|place| words[*place] == word);
    let place = found.next()?;
    found.next().is_none().then_some(place * size_of::<usize>())
}

/// The bits for kinds, by the number that Rust gives them.
mod kinds {
    pub const UNSET: u32 = 1 << 0;
    pub const NULL: u32 = 1 << 1;
    pub const BOOL: u32 = 1 << 2;
    pub const INTEGER: u32 = 1 << 3;
    pub const DECIMAL: u32 = 1 << 4;
    pub const STRING: u32 = 1 << 5;
    pub const LIST: u32 = 1 << 6;
    pub const MAP: u32 = 1 << 7;
    pub const FUNCTION: u32 = 1 << 8;
    pub const MODULE: u32 = 1 << 10;
    pub const CLASS: u32 = 1 << 11;
    pub const INSTANCE: u32 = 1 << 13;
    pub const SET: u32 = 1 << 16;
    pub const OBJECT: u32 = 1 << 21;
    pub const CELL: u32 = 1 << 22;
    pub const ALL: u32 = (1 << 26) - 1;
    pub const NUMBER: u32 = INTEGER | DECIMAL;
    /// Those without anything but the kind.
    pub const BARE: u32 = UNSET | NULL;
}

/// The same bits for what a type allows.
fn allowed(wanted: Kinds) -> u32 {
    (0..26).filter(|kind| wanted.has(Kinds::by_number(*kind))).map(|kind| 1 << kind).sum()
}

/// What more is known about a value than its kind.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Exact {
    Unknown,
    /// It is an instance of the class at this address.
    Of(usize),
    /// Its second half is this.
    Same(u64),
}

/// Where the two halves of a value are.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Held {
    /// Only in the machine's memory.
    Nowhere,
    /// There is only the kind, which is known.
    Bare,
    /// The kind is known, and this is the other half.
    Half(ir::Value),
    /// It is a decimal.
    Decimal(ir::Value),
    /// The kind, and the other half as it is in memory.
    Both(ir::Value, ir::Value),
}

/// What is known of one register at one point.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Slot {
    kinds: u32,
    exact: Exact,
    held: Held,
    /// Whether the machine's memory has something else.
    is_new: bool,
}

const GONE: Slot =
    Slot { kinds: kinds::ALL, exact: Exact::Unknown, held: Held::Nowhere, is_new: false };

impl Slot {
    fn new(kinds: u32, held: Held) -> Slot {
        Slot { kinds, exact: Exact::Unknown, held, is_new: true }
    }

    fn is(&self, kinds: u32) -> bool {
        self.kinds & !kinds == 0
    }

    fn can_be(&self, kinds: u32) -> bool {
        self.kinds & kinds != 0
    }
}

/// The least that a loop is made for: what is true each time it begins again.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Common {
    kinds: u32,
    exact: Exact,
    is_held: bool,
    is_new: bool,
}

impl From<Slot> for Common {
    fn from(slot: Slot) -> Common {
        let Slot { kinds, exact, held, is_new } = slot;
        Common { kinds, exact, is_held: held != Held::Nowhere, is_new }
    }
}

impl Common {
    fn join(self, other: Common) -> Common {
        Common {
            kinds: self.kinds | other.kinds,
            exact: if self.exact == other.exact { self.exact } else { Exact::Unknown },
            is_held: self.is_held || other.is_held,
            is_new: self.is_new || other.is_new,
        }
    }
}

/// How the halves of a value are held that can be of these kinds.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Bare,
    Half,
    Decimal,
    Both,
}

fn shape(of: u32) -> Shape {
    match of {
        kinds::DECIMAL => Shape::Decimal,
        kinds::UNSET | kinds::NULL => Shape::Bare,
        _ if of.count_ones() == 1 => Shape::Half,
        _ => Shape::Both,
    }
}

/// A way that the program can go, from the end of one block to the start of another.
struct Edge {
    block: Block,
    slots: Vec<Slot>,
    base: ir::Value,
    /// Whether it goes back.
    is_back: bool,
}

/// Why code leaves the rest to the interpreter.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// Something is not as it was when it was watched. The answer of a call is so if
    /// that is noted as well.
    Wrong,
    WrongAnswer,
    /// There is something that the interpreter has to do.
    Pause,
    /// Something has failed, and it has been noted where.
    Failed,
}

struct Exit {
    block: Block,
    why: Why,
    /// The instruction to go on with.
    at: u32,
    base: ir::Value,
    writes: Vec<(Reg, u32, Held)>,
}

/// The blocks of instructions that are made, each after those that lead to it, but for loops.
struct Order {
    starts: Vec<u32>,
    /// The place of each among them.
    places: HashMap<u32, usize>,
    /// Those that one of the later ones goes back to.
    loops: HashSet<u32>,
}

/// Whether an instruction is one that is always left to the interpreter, which then goes on.
fn is_left(op: Op) -> bool {
    matches!(
        op,
        Op::TrySetGlobal(..)
            | Op::Begin(_)
            | Op::Generate(_)
            | Op::Await(..)
            | Op::Settle(_)
            | Op::Yield(_)
            | Op::Over
            | Op::Class(..)
            | Op::SetUp(_)
            | Op::Import(..)
            | Op::Imported(..)
    )
}

/// Whether one only says what is wrong.
fn is_failure(op: Op) -> bool {
    matches!(op, Op::Throw(_) | Op::Unmet(..) | Op::Untrue(..) | Op::Undefined(_) | Op::Fail(_))
}

fn in_order(chunk: &Chunk, seen: &Seen, wish: &Wish) -> Option<Order> {
    // Where blocks begin.
    let mut begins = vec![false; chunk.code.len() + 1];
    begins[wish.at as usize] = true;
    for at in 0..chunk.code.len() as u32 {
        if matches!(chunk.code[at as usize], Op::Site(_)) {
            continue;
        }
        match live::next(chunk, at) {
            Next::To(to) => begins[to as usize] = true,
            Next::Either { on, to } => {
                begins[on as usize] = true;
                begins[to as usize] = true;
            }
            _ => {}
        }
    }
    // Those a block leads to, the one that comes right after it last.
    let leads_to = |start: u32| -> Option<Vec<u32>> {
        let mut at = start;
        loop {
            let op = chunk.code[at as usize];
            if seen.gave[at as usize] & RAN == 0 || is_failure(op) {
                return Some(Vec::new());
            }
            if is_left(op) {
                return None;
            }
            match live::next(chunk, at) {
                Next::On(count) => at += count,
                Next::To(to) => return Some(vec![to]),
                Next::Either { on, to } => return Some(vec![to, on]),
                Next::Nowhere => return Some(Vec::new()),
            }
            if begins[at as usize] {
                return Some(vec![at]);
            }
        }
    };
    // Backwards from where everything ends.
    let mut starts = Vec::new();
    let mut known = vec![false; chunk.code.len()];
    known[wish.at as usize] = true;
    let mut waiting = vec![(wish.at, leads_to(wish.at)?)];
    while let Some((start, rest)) = waiting.last_mut() {
        let start = *start;
        match rest.pop() {
            Some(next) if known[next as usize] => {}
            Some(next) => {
                known[next as usize] = true;
                waiting.push((next, leads_to(next)?));
            }
            None => {
                starts.push(start);
                waiting.pop();
            }
        }
    }
    starts.reverse();
    let places: HashMap<u32, usize> =
        starts.iter().enumerate().map(|(place, start)| (*start, place)).collect();
    let mut loops = HashSet::new();
    for start in &starts {
        let goes_back = |to: &u32| places[to] <= places[start];
        loops.extend(leads_to(*start)?.into_iter().filter(goes_back));
    }
    Some(Order { starts, places, loops })
}

/// One attempt at making a unit.
struct Making<'a> {
    builder: FunctionBuilder<'a>,
    machine: &'a Machine,
    places: &'a Places,
    wish: &'a Wish,
    chunk: &'a Rc<Chunk>,
    seen: &'a Seen,
    live: &'a Live,
    /// What each loop has turned out to need so far.
    loops: &'a mut HashMap<u32, Vec<Common>>,
    /// The kinds of registers where the code begins.
    kinds: &'a mut Vec<u32>,
    /// Whether nothing has turned up that would change what is made already.
    is_settled: bool,
    known: Vec<Value>,
    chunks: Vec<Rc<Chunk>>,

    regions: [AliasRegion; 2],
    signatures: Vec<(Signature, SigRef)>,
    /// The machine, and the frame of the call.
    engine: ir::Value,
    frame: ir::Value,

    /// Where the registers of the call are, which can move.
    base: ir::Value,
    slots: Vec<Slot>,
    /// The start of the block being made, the instruction, and the blocks before it.
    at: u32,
    edges: HashMap<u32, Vec<Edge>>,
    heads: HashMap<u32, Block>,
    exits: Vec<Exit>,
    order: &'a Order,
    place: usize,
}

/// Which part of memory is meant. What is written to one is not in any other.
#[derive(Clone, Copy)]
enum In {
    /// The registers of calls and their frames.
    Registers = 0,
    /// Objects.
    Heap = 1,
}

impl<'a> Making<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        mut builder: FunctionBuilder<'a>,
        machine: &'a Machine,
        places: &'a Places,
        wish: &'a Wish,
        chunk: &'a Rc<Chunk>,
        seen: &'a Seen,
        live: &'a Live,
        loops: &'a mut HashMap<u32, Vec<Common>>,
        kinds: &'a mut Vec<u32>,
        order: &'a Order,
    ) -> Making<'a> {
        let first = builder.create_block();
        builder.append_block_params_for_function_params(first);
        builder.switch_to_block(first);
        let &[engine, base, frame] = builder.block_params(first) else {
            unreachable!("an entry is given three things")
        };
        let regions = ["registers", "heap"].map(|name| {
            let user_id = name.len() as u32;
            builder
                .func
                .dfg
                .alias_regions
                .insert(AliasRegionData { user_id, description: name.into() })
        });
        Making {
            builder,
            machine,
            places,
            wish,
            chunk,
            seen,
            live,
            loops,
            kinds,
            is_settled: true,
            known: Vec::new(),
            chunks: Vec::new(),
            regions,
            signatures: Vec::new(),
            engine,
            frame,
            base,
            slots: vec![GONE; chunk.registers],
            at: wish.at,
            edges: HashMap::new(),
            heads: HashMap::new(),
            exits: Vec::new(),
            order,
            place: 0,
        }
    }

    /// Makes all of it, unless there is something that machine code is no good for.
    fn make(&mut self) -> bool {
        let order = self.order;
        self.begin();
        self.go_to(self.wish.at, false);
        for (place, start) in order.starts.iter().enumerate() {
            self.place = place;
            if self.begin_block(*start) && self.make_block(*start).is_none() {
                return false;
            }
            if !self.is_settled {
                return true;
            }
        }
        self.finish_exits();
        true
    }

    /// Takes the registers as they are when the code begins, and checks that their kinds
    /// are those that it is made for.
    fn begin(&mut self) {
        let at = self.wish.at;
        let start = self.machine.frames[self.machine.frames.len() - 1].base;
        if self.wish.is_start {
            // Those that hold no argument are not written yet.
            let first = 1 + self.chunk.parameters + usize::from(self.chunk.rest);
            for slot in &mut self.slots[first..] {
                *slot = Slot::new(kinds::UNSET, Held::Bare);
            }
            self.attend_at(at);
        }
        for register in 0..self.chunk.registers as Reg {
            if self.slots[register as usize].is_new || !self.live.is_live(at, register) {
                continue;
            }
            let value = self.machine.stack[start + register as usize];
            let given = match self.wish.is_start {
                true => self.seen.given.get(register as usize).copied().unwrap_or(0),
                false => 0,
            };
            let kinds = &mut self.kinds[register as usize];
            *kinds |= super::help::kind_of(value) | given;
            let kinds = *kinds;
            self.expect(register, kinds, at, Why::Wrong);
            self.hold(register);
        }
        if !self.wish.is_start {
            self.expect_strides(start);
        }
    }

    /// A loop over a list that has begun keeps to how far apart its items are.
    fn expect_strides(&mut self, start: usize) {
        for op in self.chunk.code.iter() {
            let Op::Next(place, ..) = *op else { continue };
            let stride = self.machine.stack[start + place as usize + 2];
            if self.slots[place as usize].kinds == kinds::LIST
                && let Value::Integer(stride) = stride
                && let Held::Half(held) = self.slots[place as usize + 2].held
                && self.slots[place as usize + 2].exact == Exact::Unknown
            {
                let is_it = self.builder.ins().icmp_imm_s(IntCC::Equal, held, stride);
                self.check(is_it, self.wish.at, Why::Wrong);
                self.slots[place as usize + 2].exact = Exact::Same(stride as u64);
            }
        }
    }

    // Where ways meet

    /// Ends the block that is being made by going to an instruction.
    fn go_to(&mut self, to: u32, is_back: bool) {
        let block = self.builder.create_block();
        self.builder.ins().jump(block, &[]);
        self.go_from(block, to, is_back);
    }

    /// The same, from a block that something else jumps to and that has nothing in it yet.
    fn go_from(&mut self, block: Block, to: u32, is_back: bool) {
        let mut slots = self.slots.clone();
        for (register, slot) in slots.iter_mut().enumerate() {
            if !self.live.is_live(to, register as Reg) {
                *slot = GONE;
            }
        }
        let edge = Edge { block, slots, base: self.base, is_back };
        if self.order.places.get(&to).is_some_and(|place| *place <= self.place)
            && self.heads.contains_key(&to)
        {
            self.go_back(edge, to);
        } else {
            self.edges.entry(to).or_default().push(edge);
        }
    }

    /// Goes back to the start of a loop, if what it was made for still holds.
    fn go_back(&mut self, edge: Edge, to: u32) {
        let wanted = &self.loops[&to];
        let joined: Vec<Common> = wanted
            .iter()
            .zip(&edge.slots)
            .map(|(wanted, slot)| wanted.join(Common::from(*slot)))
            .collect();
        if joined != *wanted {
            self.loops.insert(to, joined);
            self.is_settled = false;
            return;
        }
        let wanted = joined;
        let block = self.heads[&to];
        self.fill_edge(edge, to, block, Some(&wanted));
    }

    /// Goes on with the next block, answering false if nothing leads there.
    fn begin_block(&mut self, start: u32) -> bool {
        let Some(edges) = self.edges.remove(&start) else { return false };
        let is_loop = self.order.loops.contains(&start);
        self.at = start;
        let count = self.chunk.registers;

        let mut common: Option<Vec<Common>> =
            if is_loop { self.loops.get(&start).cloned() } else { None };
        for edge in &edges {
            let slots = edge.slots.iter().map(|slot| Common::from(*slot));
            common = Some(match common {
                None => slots.collect(),
                Some(known) => known.iter().zip(slots).map(|(a, b)| a.join(b)).collect(),
            });
        }
        let Some(common) = common else { return false };

        let block = self.builder.create_block();
        if !is_loop && edges.len() == 1 {
            // Everything stays where it is.
            for edge in edges {
                (self.slots, self.base) = (edge.slots.clone(), edge.base);
                self.fill_edge(edge, start, block, None);
            }
            self.builder.switch_to_block(block);
            return true;
        }

        // Each half that is held comes as something the block is given.
        let mut slots = Vec::with_capacity(count);
        let base = self.builder.append_block_param(block, I64);
        for common in &common {
            let held = if !common.is_held {
                Held::Nowhere
            } else {
                match shape(common.kinds) {
                    Shape::Bare => Held::Bare,
                    Shape::Half => Held::Half(self.builder.append_block_param(block, I64)),
                    Shape::Decimal => Held::Decimal(self.builder.append_block_param(block, F64)),
                    Shape::Both => {
                        let kind = self.builder.append_block_param(block, I64);
                        Held::Both(kind, self.builder.append_block_param(block, I64))
                    }
                }
            };
            slots.push(Slot {
                kinds: common.kinds,
                exact: common.exact,
                held,
                is_new: common.is_new,
            });
        }
        for edge in edges {
            self.fill_edge(edge, start, block, Some(&common));
        }
        self.builder.switch_to_block(block);
        self.base = base;
        self.slots = slots;
        if is_loop {
            self.loops.insert(start, common);
            self.heads.insert(start, block);
        }
        true
    }

    /// Writes what is between the end of one block and the start of another: it brings what is held
    /// into the shape that is wanted there, if that is not simply the one it has.
    fn fill_edge(&mut self, edge: Edge, to: u32, block: Block, wanted: Option<&[Common]>) {
        let before = (std::mem::replace(&mut self.slots, edge.slots), self.base);
        self.base = edge.base;
        self.builder.switch_to_block(edge.block);
        if edge.is_back {
            self.attend_at(to);
        }
        let mut given: Vec<BlockArg> = Vec::new();
        if let Some(common) = wanted {
            given.push(self.base.into());
            for (register, common) in common.iter().enumerate() {
                if !common.is_held {
                    continue;
                }
                self.hold(register as Reg);
                let slot = self.slots[register];
                match shape(common.kinds) {
                    Shape::Bare => {}
                    Shape::Half => given.push(self.half(slot).into()),
                    Shape::Decimal => given.push(self.decimal(slot).into()),
                    Shape::Both => {
                        given.push(self.kind(slot).into());
                        given.push(self.bits(slot).into());
                    }
                }
            }
        }
        self.builder.ins().jump(block, &given);
        (self.slots, self.base) = before;
    }

    /// Lets the machine see to what it was signalled for, if it was, on the way to an
    /// instruction.
    fn attend_at(&mut self, to: u32) {
        let signal = self.builder.ins().iconst(I64, self.places.signal as i64);
        let is_signalled = self.builder.ins().uload8(I64, MemFlagsData::trusted(), signal, 0);
        let (attends, on) = (self.builder.create_block(), self.builder.create_block());
        self.builder.set_cold_block(attends);
        self.builder.ins().brif(is_signalled, attends, &[], on, &[]);
        self.builder.switch_to_block(attends);
        let place = &raw const self.chunk.code[to as usize];
        let next = self.number(place.addr() as i64);
        self.store(In::Registers, next, self.frame, offset_of!(super::Frame, pc) as i32);
        for (register, kinds, held) in self.unwritten(to) {
            self.write(self.base, register, kinds, held);
        }
        let stops = self.help(super::help::attend as *const () as usize, &[self.engine], &[I64]);
        let goes_on = self.builder.ins().icmp_imm_s(IntCC::Equal, stops[0], 0);
        self.check(goes_on, to, Why::Pause);
        self.builder.ins().jump(on, &[]);
        self.builder.switch_to_block(on);
    }

    // Memory

    fn flags(&self, part: In) -> MemFlagsData {
        MemFlagsData::trusted().with_alias_region(Some(self.regions[part as usize]))
    }

    fn load(&mut self, part: In, from: ir::Value, place: i32) -> ir::Value {
        let flags = self.flags(part);
        self.builder.ins().load(I64, flags, from, place)
    }

    /// The same for what never changes once it is there.
    fn load_fixed(&mut self, from: ir::Value, place: i32) -> ir::Value {
        let flags = MemFlagsData::trusted().with_readonly(true);
        self.builder.ins().load(I64, flags, from, place)
    }

    fn store(&mut self, part: In, value: ir::Value, to: ir::Value, place: i32) {
        let flags = self.flags(part);
        self.builder.ins().store(flags, value, to, place);
    }

    fn number(&mut self, number: i64) -> ir::Value {
        self.builder.ins().iconst(I64, number)
    }

    /// Calls a function of the machine's.
    fn help(
        &mut self,
        function: usize,
        given: &[ir::Value],
        answers: &[ir::Type],
    ) -> Vec<ir::Value> {
        let types: Vec<_> =
            given.iter().map(|value| self.builder.func.dfg.value_type(*value)).collect();
        let signature = self.signature(signature(&types, answers));
        let function = self.number(function as i64);
        let call = self.builder.ins().call_indirect(signature, function, given);
        self.builder.inst_results(call).to_vec()
    }

    fn signature(&mut self, signature: Signature) -> SigRef {
        if let Some(known) = self.signatures.iter().find(|known| known.0 == signature) {
            return known.1;
        }
        let made = self.builder.import_signature(signature.clone());
        self.signatures.push((signature, made));
        made
    }

    // Values

    /// The kind of a value that is held.
    fn kind(&mut self, slot: Slot) -> ir::Value {
        match slot.held {
            Held::Both(kind, _) => kind,
            _ => self.number(slot.kinds.trailing_zeros().into()),
        }
    }

    /// Its other half as it is in memory.
    fn bits(&mut self, slot: Slot) -> ir::Value {
        match slot.held {
            Held::Both(_, half) | Held::Half(half) => half,
            Held::Decimal(half) => self.builder.ins().bitcast(I64, MemFlagsData::new(), half),
            Held::Bare | Held::Nowhere => self.number(0),
        }
    }

    /// Its other half if it is none of the bare kinds and no decimal.
    fn half(&mut self, slot: Slot) -> ir::Value {
        match slot.held {
            Held::Both(_, half) if slot.kinds == kinds::BOOL => {
                self.builder.ins().band_imm_u(half, 0xff)
            }
            _ => self.bits(slot),
        }
    }

    fn decimal(&mut self, slot: Slot) -> ir::Value {
        match slot.held {
            Held::Decimal(half) => half,
            _ => {
                let bits = self.bits(slot);
                self.builder.ins().bitcast(F64, MemFlagsData::new(), bits)
            }
        }
    }

    /// Sees to it that the value of a register is held, and answers what is known of it.
    fn hold(&mut self, register: Reg) -> Slot {
        let slot = self.slots[register as usize];
        if slot.held != Held::Nowhere {
            return slot;
        }
        let place = i32::from(register) * 16;
        let held = self.load_as(In::Registers, slot.kinds, self.base, place);
        self.slots[register as usize].held = held;
        self.slots[register as usize]
    }

    /// Reads a value that is of these kinds.
    fn load_as(&mut self, part: In, kinds: u32, from: ir::Value, place: i32) -> Held {
        let flags = self.flags(part);
        match shape(kinds) {
            Shape::Bare => Held::Bare,
            Shape::Decimal => Held::Decimal(self.builder.ins().load(F64, flags, from, place + 8)),
            Shape::Half if kinds == kinds::BOOL => {
                Held::Half(self.builder.ins().uload8(I64, flags, from, place + 8))
            }
            Shape::Half => Held::Half(self.load(part, from, place + 8)),
            Shape::Both => {
                let kind = self.load(part, from, place);
                Held::Both(kind, self.load(part, from, place + 8))
            }
        }
    }

    /// Writes a value to a register in memory.
    fn write(&mut self, base: ir::Value, register: Reg, kinds: u32, held: Held) {
        self.put(In::Registers, base, i32::from(register) * 16, kinds, held);
    }

    fn put(&mut self, part: In, to: ir::Value, place: i32, kinds: u32, held: Held) {
        let slot = Slot::new(kinds, held);
        let kind = self.kind(slot);
        self.store(part, kind, to, place);
        match held {
            Held::Bare | Held::Nowhere => {}
            Held::Half(half) | Held::Decimal(half) | Held::Both(_, half) => {
                self.store(part, half, to, place + 8);
            }
        }
    }

    /// Those that have to be written before anybody else goes on with an instruction.
    fn unwritten(&self, at: u32) -> Vec<(Reg, u32, Held)> {
        let slots = self.slots.iter().enumerate();
        slots
            .filter(|(register, slot)| slot.is_new && self.live.is_live(at, *register as Reg))
            .map(|(register, slot)| (register as Reg, slot.kinds, slot.held))
            .collect()
    }

    /// Writes all that is still used from an instruction on.
    fn write_all(&mut self, at: u32) {
        for (register, kinds, held) in self.unwritten(at) {
            self.write(self.base, register, kinds, held);
            self.slots[register as usize].is_new = false;
        }
    }

    fn write_one(&mut self, register: Reg) {
        let slot = self.slots[register as usize];
        if slot.is_new {
            self.write(self.base, register, slot.kinds, slot.held);
            self.slots[register as usize].is_new = false;
        }
    }

    fn set(&mut self, register: Reg, kinds: u32, held: Held) {
        self.slots[register as usize] = Slot::new(kinds, held);
    }

    // Checks

    /// A block that leaves an instruction to the interpreter.
    fn exit(&mut self, at: u32, why: Why) -> Block {
        let writes = self.unwritten(at);
        let base = self.base;
        let is_same = |exit: &Exit| {
            (exit.at, exit.why, exit.base) == (at, why, base) && exit.writes == writes
        };
        if let Some(exit) = self.exits.last().filter(|exit| is_same(exit)) {
            return exit.block;
        }
        let block = self.builder.create_block();
        self.builder.set_cold_block(block);
        self.exits.push(Exit { block, why, at, base, writes });
        block
    }

    /// Goes on only if something holds.
    fn check(&mut self, holds: ir::Value, at: u32, why: Why) {
        let exit = self.exit(at, why);
        let on = self.builder.create_block();
        self.builder.ins().brif(holds, on, &[], exit, &[]);
        self.builder.switch_to_block(on);
    }

    fn check_not(&mut self, holds: ir::Value, at: u32, why: Why) {
        let exit = self.exit(at, why);
        let on = self.builder.create_block();
        self.builder.ins().brif(holds, exit, &[], on, &[]);
        self.builder.switch_to_block(on);
    }

    /// Whether a kind is one of some.
    fn is_among(&mut self, kind: ir::Value, wanted: u32) -> ir::Value {
        if wanted.count_ones() == 1 {
            return self.builder.ins().icmp_imm_s(
                IntCC::Equal,
                kind,
                i64::from(wanted.trailing_zeros()),
            );
        }
        if wanted == kinds::NUMBER {
            let first = self.builder.ins().iadd_imm_s(kind, -3);
            return self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThan, first, 2);
        }
        let all = self.number(wanted.into());
        let bit = self.builder.ins().ushr(all, kind);
        self.builder.ins().band_imm_u(bit, 1)
    }

    /// Counts on a register being of the kinds that were seen, if that says enough to be of use.
    fn expect(&mut self, register: Reg, seen: u32, at: u32, why: Why) {
        let seen = seen & kinds::ALL;
        if seen.count_ones() == 1 || seen == kinds::NUMBER {
            self.narrow(register, seen, at, why);
        }
    }

    /// Goes on only if a register is one of some kinds. Answers false if it can't be.
    fn narrow(&mut self, register: Reg, wanted: u32, at: u32, why: Why) -> bool {
        let slot = self.slots[register as usize];
        if slot.is(wanted) {
            return true;
        }
        let left = slot.kinds & wanted;
        if left == 0 {
            return false;
        }
        let kind = match slot.held {
            Held::Nowhere => self.load(In::Registers, self.base, i32::from(register) * 16),
            _ => self.kind(slot),
        };
        let is_it = self.is_among(kind, left);
        self.check(is_it, at, why);
        self.slots[register as usize].kinds = left;
        self.slim(register);
        true
    }

    /// Holds a value in the way that fits what is now known of its kind.
    fn slim(&mut self, register: Reg) {
        let slot = self.slots[register as usize];
        if !matches!(slot.held, Held::Both(..)) {
            return;
        }
        self.slots[register as usize].held = match shape(slot.kinds) {
            Shape::Bare => Held::Bare,
            Shape::Half => Held::Half(self.half(slot)),
            Shape::Decimal => Held::Decimal(self.decimal(slot)),
            Shape::Both => return,
        };
    }

    fn finish_exits(&mut self) {
        let mut all = std::mem::take(&mut self.exits);
        for exit in all.drain(..) {
            self.builder.switch_to_block(exit.block);
            for (register, kinds, held) in exit.writes {
                self.write(exit.base, register, kinds, held);
            }
            let kind = if exit.why == Why::Failed { super::FAILED } else { GAVE_UP };
            if exit.why != Why::Failed {
                let place = &raw const self.chunk.code[exit.at as usize];
                let next = self.number(place.addr() as i64);
                self.store(In::Registers, next, self.frame, offset_of!(super::Frame, pc) as i32);
            }
            if matches!(exit.why, Why::Wrong | Why::WrongAnswer) {
                let number = self.builder.ins().iconst(ir::types::I32, i64::from(self.wish.number));
                let flags = MemFlagsData::trusted();
                self.builder.ins().store(flags, number, self.engine, self.places.wrong);
                if exit.why == Why::WrongAnswer {
                    let yes = self.builder.ins().iconst(I8, 1);
                    self.builder.ins().store(flags, yes, self.engine, self.places.returned);
                }
            }
            let (kind, nothing) = (self.number(kind), self.number(0));
            self.builder.ins().return_(&[kind, nothing]);
        }
    }

    // What the code knows

    /// Keeps something whose address is in the code.
    fn knows(&mut self, value: Value) {
        self.known.push(value);
    }

    fn knows_chunk(&mut self, chunk: &Rc<Chunk>) {
        if !self.chunks.iter().any(|known| Rc::ptr_eq(known, chunk)) {
            self.chunks.push(chunk.clone());
        }
    }
}

/// The two halves of a value, as numbers.
fn halves(value: Value) -> (u32, u64) {
    let kind = super::help::kind_of(value);
    if kind & kinds::BARE != 0 {
        return (kind, 0);
    }
    if let Value::Bool(value) = value {
        return (kind, value.into());
    }
    // SAFETY: every other kind has a second half, which is all written.
    (kind, unsafe { (&raw const value).cast::<u64>().add(1).read() })
}

fn address(class: Gc<Class>) -> usize {
    class.address()
}

const _: () = assert!(size_of::<Gc<Cell<Value>>>() == 8 && size_of::<Rc<Chunk>>() == 8);
