<?php

namespace ClassConstantAccess;

use function PHPStan\dumpType;

abstract class Base
{
	/** @param static::A $v */
	public function one($v): void { dumpType($v); }

	/** @param static::X_* $v */
	public function many($v): void { dumpType($v); }

	/** @return static::A */
	public function get() { return 1; }

	/** @var static::X_* */
	public $p;

	/** @return static::class */
	public function cls() { return static::class; }

	public function inside(): void
	{
		dumpType($this->get());
		dumpType($this->p);
		$this->one(5);
		$this->many('z');
	}
}

final class Leaf extends Base
{
	public const A = 'a';
	public const X_ONE = 1;
	public const X_TWO = 'two';
}

class Mid extends Base
{
	public const A = 9;
	public const X_M = 3;
}

/**
 * @template T of Base
 * @param T $b
 * @param T::A $a
 */
function viaTemplate(Base $b, $a): void { dumpType($a); }

function f(Base $b, Leaf $l, Mid $m): void
{
	$b->one(5);
	$b->many(5);
	$l->one('b');
	$l->one('a');
	$l->many('three');
	$l->many(1);
	$m->one('a');
	$m->many(4);
	$m->many(3);
	dumpType($b->get());
	dumpType($l->get());
	dumpType($m->get());
	dumpType($l->p);
	dumpType($m->p);
	dumpType($b->p);
	viaTemplate($l, 'zz');
	viaTemplate($m, 9);
	viaTemplate($m, 8);
}

abstract class Code
{
	/** @param static::* $value */
	public function __construct(public int $value) {}

	/** @return static::* */
	abstract public function code(): int;
}

final class Status extends Code
{
	public const OK = 200;
	public const GONE = 410;

	public function code(): int
	{
		return $this->value;
	}
}

interface HasLevels
{
	public const LOW = 1;

	/** @param static::* $level */
	public function level(int $level): void;
}

enum Size: string
{
	case S = 's';
	case M = 'm';

	/** @param static::* $size */
	public static function of($size): void {}
}

function g(HasLevels $h): void
{
	$a = new Status(200);
	$b = new Status(201);
	dumpType($a->code());
	$h->level(9);
	Size::of(Size::S);
	Size::of('s');
}
