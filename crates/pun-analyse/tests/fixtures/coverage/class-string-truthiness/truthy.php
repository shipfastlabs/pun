<?php

namespace ClassStringTruthiness;

class Foo
{
	/** @var class-string<Foo> */
	protected $using;

	/** @var class-string */
	protected $plain;

	/** @var class-string<Foo>|null */
	protected $nullable;

	public function a(): int
	{
		if ($this->using) {
			return 1;
		}

		return 2;
	}

	public function b(): int
	{
		return $this->plain ? 1 : 2;
	}

	public function c(): int
	{
		return $this->nullable ? 1 : 2;
	}
}

/** @param class-string<Foo> $c */
function f(string $c, string $s): int
{
	if ($c) {
		return 1;
	}

	if (!$c) {
		return 3;
	}

	return $c ? 2 : 3;
}

/** @param class-string $c */
function g(string $c): bool
{
	return (bool) $c && $c && strlen($c) > 0;
}

/** @param interface-string $i @param trait-string $t @param enum-string $e */
function h(string $i, string $t, string $e): int
{
	return ($i ? 1 : 0) + ($t ? 1 : 0) + ($e ? 1 : 0);
}

function literal(): int
{
	return Foo::class ? 1 : 2;
}

/** @param class-string<Foo>|null $c */
function nullable(?string $c): int
{
	if ($c) {
		return 1;
	}

	return $c ?: 2;
}

/** @param class-string<Foo> $c */
function narrowing(string $c): void
{
	if ($c) {
		echo $c;
	} else {
		echo $c;
	}
}
