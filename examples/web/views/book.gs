import { Page } from "./page";

function Card({ entry }) {
    return (
        <article>
            <p>{entry.text}</p>
            <footer>
                <span>{entry.name}</span>
                <a href={`/entries/${entry.id}`}>No. {entry.id}</a>
            </footer>
        </article>
    );
}

export function Book({ entries, name = "", text = "", isMissing = false }) {
    return (
        <Page title="Guest book">
            <form method="post" action="/entries">
                <textarea name="text" rows="3" placeholder="Write something" aria-label="Text">{text}</textarea>
                <div>
                    <input name="name" value={name} placeholder="Your name" aria-label="Name" />
                    <button>Sign</button>
                </div>
                {if (isMissing) { <p role="alert">Both are needed: what you write, and your name.</p> }}
            </form>
            {entries.map(entry => <Card entry={entry} />)}
        </Page>
    );
}
