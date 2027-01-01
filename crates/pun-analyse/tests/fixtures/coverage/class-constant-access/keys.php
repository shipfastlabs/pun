<?php

namespace ClassConstantKeys;

class Row
{
    const ID = 0;
    const NAME = 'name';

    /**
     * @param array{static::ID: string} $shape
     * @param array{static::ID: string, ...<static::NAME, int>} $open
     * @param array<static::NAME, int> $map
     */
    public function fill(array $shape, array $open, array $map): void
    {
    }
}

class Tagged extends Row
{
    const ID = 5;

    public function inside(): void
    {
        $this->fill([5 => 'x'], [5 => 'x'], ['other' => 1]);
        $this->fill(['x'], ['x', 'name' => 1], ['name' => 1]);
        $this->fill(['x'], ['x', 'name' => 'y'], ['name' => 'y']);
    }
}
