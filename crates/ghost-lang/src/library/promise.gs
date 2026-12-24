class Promise {
    private state = null;

    constructor(...given) { prepare(this, given); }

    resolve(value = null) { return resolve(this, value); }
    reject(error) { return reject(this, error); }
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
        for (let key, promise in promises) { wait(key, promise); }
        return all;
    }

    static race(promises) {
        gather("Promise.race()", promises);
        const first = new Promise();
        const wait = async (promise) => {
            try { first.resolve(await promise); } catch (error) { first.reject(error); }
        };
        for (let promise in promises) { wait(promise); }
        return first;
    }
}
