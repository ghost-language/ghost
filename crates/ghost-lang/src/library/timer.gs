async function every(milliseconds, act) {
    let due = clock();
    while (true) {
        // What was missed is not made up for.
        due = latest(due + milliseconds, clock());
        await until(due);
        await act();
    }
}

async function after(milliseconds, act) {
    await wait(milliseconds);

    return await act();
}

const parts = [every, after];
