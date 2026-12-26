import { Page } from "./page";

export function Problem({ message }) {
    return (
        <Page title={message}>
            <section>
                <h1>{message}</h1>
                <a href="/">Back to the guest book</a>
            </section>
        </Page>
    );
}
