<?php

declare(strict_types=1);

namespace App;

use function PHPStan\dumpType;

/** @template T */
class Coll {}

class TaxBreakdown {}

interface Shape {}

class Circle implements Shape {}

class Other {}

class Wide {}

class Narrow extends Wide {}

class Parent1
{
    /** @var Coll<int> */
    public ?TaxBreakdown $x = null;

    /** @var Other */
    public Shape $v;

    /** @var Narrow */
    public Wide $w;

    /** @var Narrow */
    public $y;

    /** @var 'fixed' */
    public string $p = 'fixed';

    /** @var Narrow */
    public Wide $z;

    /** @var 'fixed' */
    public string $q = 'fixed';

    /** @var 'fixed' */
    public string $r = 'fixed';

    /** @var Narrow */
    protected Wide $hidden;

    public function readHidden(Child1 $child): void
    {
        dumpType($child->hidden);
    }
}

/**
 * @property TaxBreakdown $x
 * @property Other $v
 * @property Wide $w
 * @property Other $y
 * @property-read 'fixed' $p
 * @property-write int $p
 * @property-read Narrow $z
 * @property-write Wide $z
 * @property-write int $q
 * @property int $r
 * @property Wide $hidden
 */
class Child1 extends Parent1
{
    public function readHidden2(): void
    {
        dumpType($this->hidden);
    }
}

function child1(Child1 $c): void
{
    dumpType($c->x);
    dumpType($c->v);
    dumpType($c->w);
    dumpType($c->y);
    dumpType($c->p);
    $c->p = 5;
    $c->p = 'other';
    dumpType($c->z);
    $c->z = new Wide();
    $c->z = new Other();
    dumpType($c->q);
    $c->q = 5;
    dumpType($c->r);
    $c->r = 5;
}

/** @property 'base' $p */
class Base2
{
    public function __get(string $name): mixed
    {
        return null;
    }
}

class Child2 extends Base2
{
    /** @var 'child' */
    public string $p = 'child';
}

class Grandchild2 extends Child2 {}

/** @property Narrow $p */
trait TagTrait {}

class Base3
{
    public Wide $p;
}

class Child3 extends Base3
{
    use TagTrait;
}

trait PropTrait
{
    public Wide $p;
}

/** @property Narrow $p */
class Base4 {}

class Child4 extends Base4
{
    use PropTrait;
}

/** @property Narrow $p */
class Same5
{
    use PropTrait;
}

class Same6
{
    use TagTrait;

    public Wide $p;
}

function others(Child2 $c2, Grandchild2 $g2, Child3 $c3, Child4 $c4, Same5 $s5, Same6 $s6): void
{
    dumpType($c2->p);
    dumpType($g2->p);
    dumpType($c3->p);
    dumpType($c4->p);
    dumpType($s5->p);
    dumpType($s6->p);
}

trait HiddenTrait
{
    /** @var Narrow */
    protected Wide $h;
}

class Base7
{
    use HiddenTrait;

    public function read(Child7 $c): void
    {
        dumpType($c->h);
    }
}

/** @property Wide $h */
class Child7 extends Base7
{
    public function read7(): void
    {
        dumpType($this->h);
    }
}

/** @property Narrow $p */
interface PTag {}

class Base8
{
    public Wide $p;
}

class Child8 extends Base8 implements PTag {}

trait Inner
{
    public Wide $p;
}

trait Outer
{
    use Inner;
}

/** @property Narrow $p */
class Base9
{
    use Inner;
}

class Child9 extends Base9
{
    use Outer, Inner;
}

class Grandchild9 extends Child9 {}

function more(Child8 $c8, Base9 $b9, Child9 $c9, Grandchild9 $g9): void
{
    dumpType($c8->p);
    dumpType($b9->p);
    dumpType($c9->p);
    dumpType($g9->p);
}

/** @property Narrow $p */
class CycleA extends CycleB
{
    public Wide $p;
}

class CycleB extends CycleA {}

/** @property Narrow $p */
trait NestedTag {}

trait NestedOuter
{
    use NestedTag;
}

trait PlainProp
{
    public Wide $p;
}

class NestedFirst
{
    use NestedOuter, PlainProp;
}

class NestedSecond
{
    use PlainProp, NestedOuter;
}

class NestedOwn
{
    use NestedOuter;

    public Wide $p;
}

/** @property 'tag' $p */
trait ParentTag {}

class ParentTagBase
{
    use ParentTag;
}

class ParentTagChild extends ParentTagBase
{
    /** @var 'real' */
    public string $p = 'real';
}

/** @property Narrow $p */
trait FirstTag {}

/** @property Other $p */
trait DeepTag {}

trait DeepOuter
{
    use DeepTag;
}

class TwoTags
{
    use FirstTag, DeepOuter;

    public Wide $p;
}

class InheritedPropBase
{
    use NestedOuter, PlainProp;
}

class InheritedPropChild extends InheritedPropBase {}

class InheritedPropBase2
{
    use PlainProp, NestedOuter;
}

class InheritedPropChild2 extends InheritedPropBase2 {}

class ReusedBase
{
    use PlainProp;
}

class ReusedChild extends ReusedBase
{
    use NestedOuter, PlainProp;
}

/** @property Narrow $p */
class ReusedMid {}

class ReusedBase2 extends ReusedMid
{
    use PlainProp;
}

class ReusedChild2 extends ReusedBase2
{
    use PlainProp;
}

/** @property Narrow $p */
class SingleUserBase {}

class SingleUserChild extends SingleUserBase
{
    use PlainProp;
}

class NeverWriteBase
{
    public Wide $p;
}

/**
 * @property-read Wide $p
 * @property-write never $p
 */
class NeverWrite extends NeverWriteBase {}

class DecideBase
{
    public float $f = 0.0;

    public Wide $n;

    public Wide $o;

    public Wide|Other $u;

    public int|string $s = 1;

    public int|float $a = 1;
}

/**
 * @property int $f
 * @property Narrow|null $n
 * @property null $o
 * @property Narrow|null $u
 * @property 5|null $s
 * @property 5|null $a
 */
class DecideChild extends DecideBase {}

function decide(DecideChild $d): void
{
    dumpType($d->f);
    dumpType($d->n);
    dumpType($d->o);
    dumpType($d->u);
    dumpType($d->s);
    dumpType($d->a);
    $d->u = new Other();
    $d->a = 1.5;
}

function traits(
    CycleA $cycle,
    NestedFirst $nestedFirst,
    NestedSecond $nestedSecond,
    NestedOwn $nestedOwn,
    ParentTagChild $parentTag,
    TwoTags $twoTags,
    InheritedPropChild $inherited,
    InheritedPropChild2 $inherited2,
    ReusedChild $reused,
    ReusedChild2 $reused2,
    SingleUserChild $singleUser,
    NeverWrite $neverWrite,
): void {
    dumpType($cycle->p);
    dumpType($nestedFirst->p);
    dumpType($nestedSecond->p);
    dumpType($nestedOwn->p);
    dumpType($parentTag->p);
    dumpType($twoTags->p);
    dumpType($inherited->p);
    dumpType($inherited2->p);
    dumpType($reused->p);
    dumpType($reused2->p);
    dumpType($singleUser->p);
    $neverWrite->p = new Narrow();
    dumpType($neverWrite->p);
}
