class Generator {
    private state = null;

    constructor() { prepare(this); }

    next() { return next(this); }
    get isDone() { return isDone(this); }
    toString() { return text(this); }
}
