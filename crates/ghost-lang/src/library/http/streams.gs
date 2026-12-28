// Answers that come in pieces. This is one file with `http.gs`, which comes after it. What it
// calls besides is in `streams.rs`.

// Where an answer goes: to a client on the network.
class Wire {
    private number;
    readonly left;

    constructor(number, left) {
        this.number = number;
        this.left = left;
    }

    write(content) { return sendPiece(this.number, content); }
    end() { endPieces(this.number, true); }
    fail() { endPieces(this.number, false); }
}

// What an answer is read from while it comes.
abstract class Reader {
    take(want);
    leave();
}

// From another server.
class Incoming extends Reader {
    private flow;

    constructor(flow) { this.flow = flow; }

    take(want) { return take(this.flow, want); }
    leave() { leaveFlow(this.flow); }
}

// From this program itself, which writes on one side and reads on the other.
class Pipe extends Reader {
    readonly left = new Promise();
    private flow = newFlow();
    private readers = [];
    private writers = [];
    private isLeft = false;

    write(content) {
        if (this.left.isDone) { return nobody(); }
        pushFlow(this.flow, content);
        const written = new Promise();
        this.writers.push(written);
        this.look();

        return written;
    }

    end() { this.close(null); }
    fail() { this.close("what makes the answer has failed"); }

    take(want) {
        const found = new Promise();
        this.readers.push({ want, found });
        this.look();

        return found;
    }

    leave() {
        leaveFlow(this.flow);
        this.isLeft = this.left.resolve(true);
        this.look();
    }

    private close(why) {
        endFlow(this.flow, why);
        this.left.resolve(false);
        this.look();
    }

    // Gives everybody what is there by now.
    private look() {
        while (this.readers.length() > 0) {
            const { want, found } = this.readers.first();
            try {
                const item = takeNow(this.flow, want);
                if (item == null) { break; }
                found.resolve(item[0]);
            } catch (error) {
                found.reject(error);
            }
            this.readers.shift();
        }
        // Whoever writes goes on once it has been read, or there would be more and more of it. If
        // somebody still waits, what is there is not enough.
        if (isEmpty(this.flow) or this.readers.length() > 0 or this.left.isDone) {
            for (let writer in this.writers) { writer.resolve(!this.isLeft); }
            this.writers = [];
        }
    }
}

// One that was there all at once.
function readable(content) {
    const pipe = new Pipe();
    pipe.write(content);
    pipe.end();

    return pipe;
}

// What an answer and the function that makes it have between them.
class Link {
    isOver = false;
    // Whether the function looks for itself if anybody still reads.
    isSeen = false;
    // That of what is sent, which the first piece says if nothing else does.
    private type = null;
    private isTold = false;
    private wire = null;
    private begin;
    private leave;
    private giveUp;

    // `leave` is called once nobody reads any more, and `giveUp` if the function doesn't see that.
    constructor(begin, leave, giveUp) {
        this.begin = begin;
        this.leave = leave;
        this.giveUp = giveUp;
    }

    get isBegun() { return this.wire != null; }

    get isOpen() {
        this.isSeen = true;

        return !this.isOver;
    }

    // The status and the headers are sent now, unless they have been.
    open() {
        if (this.wire == null) {
            this.wire = this.begin(this.type);
            this.watch();
        }

        return this.wire;
    }

    // The first that reaches nobody says so. After the next the function doesn't go on: whoever
    // writes in a loop without looking would never end.
    write(content) {
        if (!this.isOver) { return this.open().write(content); }
        if (this.isTold and !this.isSeen) { this.giveUp(); }
        this.isTold = true;

        return nobody();
    }

    writePiece(content) {
        const [type, piece] = pieceOf(content, this.type);
        this.type = type;

        return this.write(piece);
    }

    async untilClosed() {
        this.isSeen = true;
        await this.open().left;
    }

    private async watch() {
        const isLeft = await this.wire.left;
        this.isOver = true;
        if (isLeft) { this.leave(); }
    }
}

// What the function of `stream()` gets.
class Stream {
    private link;

    constructor(link) { this.link = link; }

    get isOpen(): boolean { return this.link.isOpen; }
    async write(content) { return await this.link.writePiece(content); }
    async untilClosed() { await this.link.untilClosed(); }
}

// What the function of `events()` gets.
class EventStream {
    private link;

    constructor(link) { this.link = link; }

    get isOpen(): boolean { return this.link.isOpen; }
    async send(data, options: map = {}) { return await this.link.write(eventText(data, options)); }
    async untilClosed() { await this.link.untilClosed(); }
}

// What an answer is made by while it is sent.
class Source {
    readonly type;
    // Whether it begins before there is anything to send.
    readonly isLive;
    private make;

    constructor(type, isLive, make) {
        this.type = type;
        this.isLive = isLive;
        this.make = make;
    }

    // These have no end of their own, so a server that closes doesn't wait for it.
    get areEvents() { return this.type == "text/event-stream"; }

    // What has to be known before the headers are sent.
    async prepare(response) {}
    run(link) { return this.make(link); }
    leave() {}
}

// The values of a generator.
class Pieces extends Source {
    private generator;
    private kind = null;
    private first = null;
    private later = null;
    private isReady = false;

    constructor(generator) {
        super(null, false, null);
        this.generator = generator;
    }

    // Works out the first, which says what type they are. If it fails, there is still time to
    // answer something else.
    async prepare(response) {
        if (this.isReady) { return; }
        this.isReady = true;
        while (this.kind == null and !this.isOver) { this.first = await this.next(); }
        setType(response, this.kind);
    }

    async run(link) {
        const first = this.first ?? "";
        this.first = null;
        let isRead = await link.write(first);
        while (isRead and !this.isOver) { isRead = await link.write(await this.next()); }
    }

    private get isOver() { return this.generator.isDone and this.later == null; }

    // The bytes of the next ones. What is a promise has to be waited for.
    private async next() {
        const [kind, piece, later] = if (this.later == null) {
            gatherPieces(this.generator, this.kind);
        } else {
            promisedPiece(await this.later, this.kind);
        };
        this.kind = kind;
        this.later = later;

        return piece;
    }
}

// What another server is sending.
class Relay extends Source {
    private reader;

    constructor(reader) {
        super(null, true, null);
        this.reader = reader;
    }

    async run(link) {
        let piece = await this.reader.take("readBytes");
        while (piece != null) {
            await link.write(piece);
            piece = await this.reader.take("readBytes");
        }
    }

    leave() { this.reader.leave(); }
}

// Says what an answer is, unless that is known.
function setType(response, type) {
    if (type != null and !response.headers.has("content-type")) {
        response.header("content-type", type);
    }
}

// Has an answer made. `begin` answers where it goes, and `refuse` gets what went wrong before
// that.
async function pour(source, begin, refuse) {
    let work = null;
    const giveUp = () => { if (work is Promise) { work.stop(); } };
    const link = new Link(begin, () => source.leave(), giveUp);
    try {
        work = source.run(link);
        // What fails before it waits for anything can still be answered as it should be.
        if (source.isLive and !(work is Promise and work.isDone)) { link.open(); }
        await work;
        link.open().end();
    } catch (error) {
        if (link.isBegun) {
            report(error);
            link.open().fail();
        } else {
            await refuse(error);
        }
    }
    link.isOver = true;
}

function stream(work: function, options: map = {}): Response {
    const source = new Source(null, false, (link) => work(new Stream(link)));

    return new Response(source, options);
}

function events(work: function, options: map = {}): Response {
    const source = new Source("text/event-stream", true, (link) => work(new EventStream(link)));
    const response = new Response(source, options);
    // Whatever stands in between must not wait for more before it hands on what there is.
    for (let name, value in { "cache-control": "no-cache", "x-accel-buffering": "no" }) {
        if (response.header(name) == null) { response.header(name, value); }
    }

    return response;
}
