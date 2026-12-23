class Error {
    private raised = null;

    constructor(message, cause = null) { prepare(message, cause, this); }

    get message() { return message(this); }
    get cause() { return cause(this); }
    get kind() { return kind(this); }

    report() { return report(this); }
    toString() { return text(this); }
}
