<?php

namespace App;

final class LowerCase
{
    public readonly int $a;

    public function prepare(): void
    {
        $this->a = 1;
    }
}

final class LeadingSlash
{
    public readonly int $b;

    public function prepare(): void
    {
        $this->b = 1;
    }
}

final class OtherCaseMethod
{
    public readonly int $c;

    public function prepare(): void
    {
        $this->c = 1;
    }
}
