// What every page has around it.
export function Page({ title, children }) {
    return (
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1" />
                <title>{title}</title>
                <link rel="stylesheet" href="/site.css" />
            </head>
            <body>
                <header><a href="/">Guest book</a></header>
                <main>{children}</main>
            </body>
        </html>
    );
}
