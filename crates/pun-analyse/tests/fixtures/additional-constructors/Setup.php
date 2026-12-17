<?php

namespace App;

final class Setup
{
    public readonly int $count;

    /** @readonly */
    public string $label;

    private int $items;

    public function setUp(int $count): void
    {
        $this->count = $count;
        $this->label = 'x';
        $this->items = 0;
    }

    public function items(): int
    {
        return $this->items;
    }
}
