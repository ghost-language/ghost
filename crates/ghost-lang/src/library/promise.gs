class Promise {
    private state = null;

    constructor(...given) { prepare(this, given); }

    resolve(value = null) { return resolve(this, value); }
    reject(error) { return reject(this, error); }
    stop() { return stop(this); }
    get isDone() { return isDone(this); }
    toString() { return text(this); }

    static all(promises) {
        const answers = gather("Promise.all()", promises);
        const all = new Promise();
        let left = answers.length();
        if (left == 0) { all.resolve(answers); }

        const wait = async (key, promise) => {
            try {
                answers[key] = await promise;
                left -= 1;
                if (left == 0) { all.resolve(answers); }
            } catch (error) {
                all.reject(error);
            }
        };

        const parts = [];
        for (let key, promise in promises) { parts.push(wait(key, promise)); }
        need(all, parts);

        return all;
    }

    static race(promises) {
        gather("Promise.race()", promises);
        const first = new Promise();

        const wait = async (promise) => {
            try { first.resolve(await promise); } catch (error) { first.reject(error); }
        };

        const parts = [];
        for (let promise in promises) { parts.push(wait(promise)); }
        need(first, parts);

        return first;
    }
}
