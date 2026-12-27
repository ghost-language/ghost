// Two cards, one of which is in front of the other.
import { App, Box, run, Text, style, Column, Overlay } from "ghost:terminal";

const Quiet = style({ color: "#605f6b" });

function Card({ children }) {
    return (
        <Box width={20} height={10} align="center" vertical="center" borderColor="#6b50ff">{children}</Box>
    );
}

class Cards extends App {
    isTurned = false;

    key(key) {
        if (key == "q" or key == "escape") { return this.quit(); }
        this.isTurned = !this.isTurned;
    }

    view() {
        const hello = { block: <Card>Hello</Card>, column: 0, row: 0 };
        const goodbye = { block: <Card>Goodbye</Card>, column: 10, row: 2 };
        const [back, front] = if (this.isTurned) { [goodbye, hello]; } else { [hello, goodbye]; };

        return (
            <Column>
                <Overlay column={front.column} row={front.row}>
                    <Overlay column={back.column} row={back.row}>
                        <Text width={60} height={12} />
                        {back.block}
                    </Overlay>
                    {front.block}
                </Overlay>
                <Quiet>Press any key to swap the cards, or q to quit.</Quiet>
            </Column>
        );
    }
}

await run(new Cards());
