<?php

namespace App;

final class Lazy
{
    public readonly int $value;

    public readonly int $other;

    public function __construct(public readonly int $promoted)
    {
        $this->other = 1;
    }

    public function init(): void
    {
        $read = fn (): int => $this->value;
        $this->value = $this->other + $this->promoted;
        echo $read();
    }
}

final class Branches
{
    public readonly int $maybe;

    public function init(bool $flag): void
    {
        if ($flag) {
            $this->maybe = 1;
        }
    }
}
