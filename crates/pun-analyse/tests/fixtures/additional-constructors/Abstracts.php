<?php

namespace App;

abstract class Model
{
    public readonly int $id;

    abstract public function hydrate(string $name, int $id): void;

    public function identify(int $id): void
    {
        $this->id = $id;
    }
}

final class User extends Model
{
    public readonly string $name;

    public function hydrate(string $name, int $id): void
    {
        $this->name = $name;
        $this->identify($id);
    }
}
