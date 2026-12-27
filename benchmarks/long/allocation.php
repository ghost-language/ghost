<?php
class Point
{
    public $x;
    public $y;
    function __construct($x, $y)
    {
        $this->x = $x;
        $this->y = $y;
    }
}
$total = 0;
for ($i = 0; $i < 5000000; $i++) {
    $p = new Point($i, 1);
    $total = $total + $p->x + $p->y;
}
echo $total, "\n";
