<?php

namespace ClassConstantReceivers;

class Shape
{
    const SIDES = 1;
    const KIND_OPEN = 'open';

    /** @param static::SIDES $sides */
    public function __construct(int $sides = 1)
    {
    }

    /** @param static::SIDES $sides */
    public function resize(int $sides): void
    {
    }

    /** @param static::SIDES|null $sides */
    public function reset(?int $sides): void
    {
    }

    /** @param static::KIND_* $kind */
    public function kind(string $kind): void
    {
    }

    /** @param static::SIDES $sides */
    public static function make(int $sides): void
    {
    }

    /**
     * @param array<static::SIDES> $list
     * @param array{sides: static::SIDES} $shape
     * @param callable(static::SIDES): void $callback
     */
    public function nested(array $list, array $shape, callable $callback): void
    {
    }

    public function inside(): void
    {
        $this->resize(3);
        $this->reset(3);
        $this->reset(null);
        $this->kind('round');
        self::make(3);
        static::make(3);
        $that = $this;
        $that->resize(3);
        [$this, 'resize'](3);
        call_user_func([$this, 'resize'], 3);
        $this->nested([3], ['sides' => 3], fn (string $sides) => null);
        $this->nested([1], ['sides' => 1], fn (int $sides) => null);
    }
}

class Square extends Shape
{
    const SIDES = 4;

    public function inside(): void
    {
        $this->resize(1);
        $this->resize(4);
        parent::resize(1);
        parent::make(1);
        parent::make(4);
        self::make(1);
        Shape::make(1);
        (clone $this)->resize(1);
        [self::class, 'make'](1);
        [Shape::class, 'make'](4);
        call_user_func('ClassConstantReceivers\Square::make', 4);
        $resize = function (): void {
            $this->resize(1);
            parent::make(1);
        };
        $resize();
    }

    public static function build(): void
    {
        self::make(1);
        parent::make(1);
    }
}

final class Circle extends Shape
{
    const SIDES = 0;
    const KIND_ROUND = 'round';

    public function inside(): void
    {
        $this->resize(1);
        $this->kind('flat');
        $this->kind('round');
        self::make(1);
        parent::make(0);
    }
}

abstract class Sized
{
    /** @param static::SIZE $size */
    public function size(int $size): void
    {
        $this->size(1);
    }
}

class Small extends Sized
{
    const SIZE = 5;

    public function inside(): void
    {
        $this->size(5);
        $this->size(1);
        parent::size(1);
    }
}

/** @phpstan-type Flag static::ON */
class Flags
{
    const ON = 1;
    const OFF = 2;

    /** @phpstan-assert static::ON $flag */
    public function on(int $flag): void
    {
    }

    /** @phpstan-assert-if-true static::O* $flag */
    public function any(int $flag): bool
    {
        return true;
    }

    /** @param Flag $flag */
    public function alias(int $flag): void
    {
    }

    public function inside(): void
    {
        $this->alias(2);
    }
}

function outside(Shape $shape, Square $square, Circle $circle): void
{
    [$shape, 'resize'](3);
    [$square, 'resize'](1);
    call_user_func([$circle, 'kind'], 'flat');
    call_user_func_array([$square, 'resize'], [1]);
    $square::make(1);
    Square::make(1);
    (new Flags())->alias(2);
    new Square(1);
    new Circle(0);
}
