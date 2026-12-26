// Pictures in front of each other, whose borders go through several colours.
import { Box, Overlay, Text, isDark } from "ghost:terminal";

const [near, far, ink] = if (isDark) { ["#3a3943", "#201f26", "#fffaf1"]; } else { ["#858392", "#bfbcc8", "#4d4c57"]; };

function Card({ children }) {
    return (
        <Box
            borderColor={["#ff388b", "#6b50ff", "#12c78f", "#6b50ff", "#eb4268"]}
            color={ink}
            width={16}
            height={9}
            align="center"
            vertical="center"
        >
            {children}
        </Box>
    );
}

const slashes = ("/".repeat(43) + "\n").repeat(16) + "/".repeat(43);

let picture = (
    <Overlay column={5} row={2}>
        <Text color={far}>{slashes}</Text>
        <Text color={near}>{slashes}</Text>
    </Overlay>
);
const cards = [["Bitter Melon", 22, 1], ["Sriracha", 11, 7], ["Pickles", 4, 2]];
for (let [name, column, row] in cards) {
    picture = <Overlay column={column} row={row}>{picture}<Card>{name}</Card></Overlay>;
}
console.log(picture);
