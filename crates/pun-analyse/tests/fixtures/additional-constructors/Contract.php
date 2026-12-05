<?php

namespace App;

interface Bootable
{
    public function start(): void;
}

final class ViaInterface implements Bootable
{
    public readonly int $one;

    public function start(): void
    {
        $this->one = 1;
    }
}

interface Startable
{
    public function start(): void;
}

final class ViaClassName implements Startable
{
    public readonly int $two;

    public function start(): void
    {
        $this->two = 2;
    }
}
