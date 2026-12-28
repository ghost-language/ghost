// What `ghost:process` has that is written in Ghost. What it calls besides is in `process.rs`.

// How a program has ended, and what it has printed.
class Result {
    readonly code;
    readonly errors;
    private content;

    constructor(code, content, errors) {
        this.code = code;
        this.content = content;
        this.errors = errors;
    }

    get output(): string { return textOf(this.content); }

    isOk(): boolean { return this.code == 0; }
    bytes(): Bytes { return this.content; }
}

// A program that runs beside this one.
class Process {
    readonly id;
    private number;
    private result = null;

    constructor([number, id]) {
        this.number = number;
        this.id = id;
    }

    get isRunning(): boolean { return isRunning(this.number); }

    write(content: string | Bytes) { write(this.number, content); }

    async readLine() { return await readLine(this.number); }

    async eachLine(work: function) {
        let line = await readLine(this.number);
        while (line != null) {
            await work(line);
            line = await readLine(this.number);
        }
    }

    async finish(): Result {
        // Everybody who asks gets the same.
        this.result = this.result ?? finish(this.number);
        const [code, output, errors] = await this.result;

        return new Result(code, output, errors);
    }

    stop() { stop(this.number); }
}

async function run(program: string, arguments: list = [], options: map = {}): Result {
    const [code, output, errors] = await runProgram(program, arguments, options);

    return new Result(code, output, errors);
}

async function shell(command: string, options: map = {}): Result {
    const [code, output, errors] = await runCommand(command, options);

    return new Result(code, output, errors);
}

function start(program: string, arguments: list = [], options: map = {}): Process {
    return new Process(startProgram(program, arguments, options));
}

const parts = { run, shell, start, Process, Result };
