<?php

namespace App;

final class Flow
{
    public readonly int $first;

    public readonly int $second;

    public readonly int $third;

    public function init(self $other): void
    {
        echo $this->first;
        $this->first = 1;
        $this->first = 2;
        $other->second = 3;
        $this->helper();
    }

    private function helper(): void
    {
        $this->third = 4;
    }
}

final class Both
{
    public readonly int $value;

    public function __construct()
    {
        $this->value = 1;
    }

    public function init(): void
    {
        $this->value = 2;
    }
}
