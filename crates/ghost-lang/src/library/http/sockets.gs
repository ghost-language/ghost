// Web sockets. This is one file with `streams.gs` before it and `http.gs` after it. What it calls
// besides is in `sockets.rs`.

// How a `Socket` reaches the other side. Each has a getter `end` with the status and the reason, or
// null while it is open.
abstract class Line {
    take();
    send(message);
    close(status, reason);
    untilOver();
}

class FarLine extends Line {
    private threads;

    constructor(threads) { this.threads = threads; }

    get end() { return endOf(this.threads); }
    take() { return takeMessage(this.threads); }
    send(message) { return sendMessage(this.threads, message); }
    close(status, reason) { closeLine(this.threads, status, reason); }
    untilOver() { return untilOver(this.threads); }
}

// One within the program, for `simulate()`.
class NearLine extends Line {
    private from;
    private to;
    // What both have of it: how it has ended, and a promise of that.
    private shared;

    constructor(from, to, shared) {
        this.from = from;
        this.to = to;
        this.shared = shared;
    }

    get end() { return this.shared.end; }
    take() { return this.from.take("message"); }

    send(message) {
        const packed = packMessage(message);
        if (this.end != null) { return nobody(); }
        this.to.write(packed);

        return somebody();
    }

    close(status, reason) {
        if (this.end != null) { return; }
        this.shared.end = [status, reason];
        this.from.leave();
        this.to.end();
        this.shared.isOver.resolve(null);
    }

    untilOver() { return this.shared.isOver; }

    static both() {
        const [one, two] = [new Pipe(), new Pipe()];
        const shared = { end: null, isOver: new Promise() };

        return [new NearLine(one, two, shared), new NearLine(two, one, shared)];
    }
}

// A connection over which both sides send messages when they like.
class Socket {
    readonly protocol;
    private line;
    private giveUp;
    // Whether anybody looks if it is still open.
    private isSeen = false;
    private isTold = false;

    // `giveUp` is called if the function that has it goes on without seeing that it is over.
    constructor(line, protocol, giveUp = null) {
        this.line = line;
        this.protocol = protocol;
        this.giveUp = giveUp;
    }

    get isOpen(): boolean {
        this.isSeen = true;

        return this.line.end == null;
    }

    get status(): number? { return this.line.end?.[0]; }
    get reason(): string? { return this.line.end?.[1]; }

    async read() {
        this.isSeen = true;

        return await this.line.take();
    }

    async eachMessage(work: function) {
        let message = await this.read();
        while (message != null) {
            await work(message);
            message = await this.read();
        }
    }

    // As with a `Stream`, the first that reaches nobody says so, and the next is one too many.
    async send(message) {
        const isSent = await this.line.send(message);
        if (!isSent) {
            if (this.isTold and !this.isSeen and this.giveUp != null) { this.giveUp(); }
            this.isTold = true;
        }

        return isSent;
    }

    async untilClosed() {
        this.isSeen = true;
        await this.line.untilOver();
    }

    async stop(status: number = 1000, reason: string = "") {
        checkEnd(status, reason);
        this.line.close(status, reason);
        await this.line.untilOver();
    }
}

// What a route answers that wants to go on with messages.
class Talk extends Source {
    readonly options;

    constructor(work, options) {
        super(null, true, work);
        this.options = options;
    }

    // Has the function talk, and says goodbye once it has nothing more to say.
    async begin(line, protocol) {
        let work = null;
        const giveUp = () => { if (work is Promise) { work.stop(); } };
        try {
            work = this.run(new Socket(line, protocol, giveUp));
            await work;
            line.close(1000, "");
        } catch (error) {
            report(error);
            line.close(1011, "");
        }
    }
}

function socket(work: function, options: map = {}): Response {
    return new Response(new Talk(work, readSocket(options)));
}

async function connect(url: string, options: map = {}): Socket {
    const [threads, protocol] = await join(url, options);

    return new Socket(new FarLine(threads), protocol);
}
