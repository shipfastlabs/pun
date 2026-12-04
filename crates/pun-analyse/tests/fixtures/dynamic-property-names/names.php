<?php

namespace DynamicPropertyNames;

use function PHPStan\dumpType;

class Open
{
    public int $count = 0;
}

final class Magic
{
    public function __get(string $key): string
    {
        return $key;
    }

    public function __set(string $key, mixed $value): void
    {
    }
}

final class Names
{
    public int $known = 1;

    public ?string $nullable = null;

    public function constantNames(bool $flag, self $other): void
    {
        $name = 'missing';
        $read = $this->$name;
        $read = $this->{'missing'};
        $read = $this->{'known'};
        $either = $flag ? 'known' : 'unknown';
        $read = $this->$either;
        $read = $other->{'gone'};
        $field = 'away';
        $read = $other->$field;
    }

    public function constantWrite(): void
    {
        $name = 'written';
        $this->$name = 3;
        dumpType($this->$name);
        $read = $this->written;
    }

    public function bracedLiteralIsTheBareName(): void
    {
        $this->{'absent'} = 1;
        dumpType($this->absent);
        $this->nullable = 'b';
        dumpType($this->{'nullable'});
    }

    public function reassignedNameIsForgotten(): void
    {
        $name = 'first';
        $this->$name = 1;
        $name = 'second';
        $read = $this->$name;
    }

    public function dynamicWrite(string $name): void
    {
        $this->$name = 5;
        dumpType($this->$name);
        dumpType($this->known);
        dumpType($this->nullable);
    }

    public function constantNameOfAKnownProperty(): void
    {
        $name = 'nullable';
        $this->$name = 'x';
        dumpType($this->$name);
        dumpType($this->nullable);
        $this->{'nullable'} = 'a';
        dumpType($this->nullable);
    }
}

function holders(\stdClass $object, Open $open, Magic $magic, Open|\stdClass $either, string $key): void
{
    $object->$key = 1;
    dumpType($object->$key);
    $open->extra = 2;
    dumpType($open->extra);
    $magic->$key = 5;
    dumpType($magic->$key);
    $either->count = 6;
    dumpType($either->count);
    $open->{'count'} = 7;
    dumpType($open->count);
    $open->$key = 'str';
    dumpType($open->$key);
    dumpType($open->count);
}

final class Narrowing
{
    public function __construct(public Open $holder)
    {
    }

    public function chainedWriteIsRemembered(): void
    {
        $name = 'extra';
        $this->holder->$name = 1;
        $read = $this->holder->$name;
        $this->holder->{'other'} = 2;
        dumpType($this->holder->other);
    }

    public function issetNarrowsTheFetch(bool $flag, object $object): void
    {
        $name = $flag ? 'a' : 'b';
        if (isset($this->$name)) {
            $read = $this->$name;
        }
        $field = 'c';
        if (!empty($this->$field)) {
            $read = $this->$field;
        }
    }

    /** @param array{'missing'|'absent'} $keys */
    public function propertyExistsOnAnExpressionName(Open $open, array $keys, Open $other, string $name): void
    {
        if (\property_exists($open, $keys[0])) {
            $read = $open->{$keys[0]};
        }
        if (\property_exists($other, $name) && $name !== '') {
            $read = $other->$name;
        }
    }

    public function propertyExistsOnASingleConstantName(Open $open, Open $other, bool $flag): ?int
    {
        $name = 'x';
        if (\property_exists($open, $name) && $flag) {
            $read = $open->x;
            $read = $open->$name;
        }
        $field = 'y';
        if (!\property_exists($other, $field)) {
            return null;
        }
        $read = $other->y;

        return 1;
    }

    public function comparedPropertyExistsTakesTheComparisonsContext(Open $o): void
    {
        $name = 'extra';
        if (\property_exists($o, $name) === false) {
            $read = $o->extra;
        }
        if (\property_exists($o, 'literal') === false) {
            $read = $o->literal;
        }
        $null = 'n1';
        if (\property_exists($o, $null) == null) {
            $read = $o->n1;
        }
        $zero = 'n2';
        if (\property_exists($o, $zero) == 0) {
            $read = $o->n2;
        }
        $notZero = 'n3';
        if (\property_exists($o, $notZero) != 0) {
            $read = $o->n3;
        }
        $one = 'n4';
        if (\property_exists($o, $one) == 1) {
            $read = $o->n4;
        }
        $notNull = 'n5';
        if (\property_exists($o, $notNull) != null) {
            $read = $o->n5;
        }
        if (empty($o->s2) == '') {
            $read = $o->s2;
        }
        if (empty($o->s3) == '0') {
            $read = $o->s3;
        }
        if (empty($o->s4) == []) {
            $read = $o->s4;
        }
    }

    public function namedArgumentsAreNormalized(Open $o, bool $flag): void
    {
        $name = $flag ? 'a' : 'b';
        if (\property_exists(object_or_class: $o, property: $name)) {
            $read = $o->$name;
        }
        $other = $flag ? 'c' : 'd';
        if (\property_exists(property: $other, object_or_class: $o)) {
            $read = $o->$other;
        }
        if (\method_exists(method: 'mm', object_or_class: $o)) {
            $o->mm();
        }
    }

    public function anEmptyNameNarrowsNothing(Open $o): void
    {
        $name = '';
        if (\property_exists($o, $name)) {
            $read = $o->{''};
        }
    }

    /** @param array{} $none */
    public function comparisonsGiveTheirOperandsTheirContext(Open $o, array $none, bool $flag): void
    {
        if (empty($o->e1) === true) {
        } else {
            $read = $o->e1;
        }
        $name = 'e2';
        if (\property_exists($o, $name) == true) {
        } else {
            $read = $o->e2;
        }
        if (isset($o->e3) <> false) {
            $read = $o->e3;
        }
        $angled = 'e4';
        if (\property_exists($o, $angled) <> 0) {
            $read = $o->e4;
        }
        if (empty($o->e5) != [...[]]) {
            $read = $o->e5;
        }
        if (empty($o->e6) != [...$none, 1]) {
            $read = $o->e6;
        }
        if (empty($o->e7) != [...$none]) {
            $read = $o->e7;
        }
        if (isset($o->e8) == [...[[]]]) {
            $read = $o->e8;
        }
        if (\property_exists($o, 'e9', ...[])) {
            $read = $o->e9;
        }
        $spread = $flag ? 'e10' : 'e11';
        if (\property_exists($o, $spread, ...[])) {
            $read = $o->$spread;
        }
        if (\property_exists(...[$o, 'e12'])) {
            $read = $o->e12;
        }
    }

    public function errorAtTheNameNotItsParenthesis(int $number): void
    {
        $read = $number->{(
            'missing'
        )};
    }
}

function returnsBool(bool $value): bool
{
    return $value;
}

function returnsInt(bool $value, int $result): int
{
    return $value ? $result : 0;
}

class CallsPassNoContext
{
    public static function staticHolder(): void
    {
        if (\property_exists(static::class, 'missing', ...[])) {
            $read = static::$missing;
        }
    }
}

function callsPassNoContext(Open $o, int $result, bool $flag): void
{
    if (returnsInt(empty($o->c1), $result) == 1) {
    } else {
        $read = $o->c1;
    }
    if (returnsBool(isset($o->c2))) {
        $read = $o->c2;
    }
    if (\boolval(isset($o->c3))) {
        $read = $o->c3;
    }
    if (\is_bool(isset($o->c4))) {
        $read = $o->c4;
    }
    if (\assert(isset($o->c5))) {
        $read = $o->c5;
    }
    if (!\assert(isset($o->c6))) {
        $read = $o->c6;
    }
    if (\assert(description: 'checked', assertion: isset($o->c7))) {
        $read = $o->c7;
    }
    if (isset($o->c8) == 1) {
        $read = $o->c8;
    }
    $method = $flag ? 'm1' : 'm2';
    if (\method_exists($o, $method, ...[])) {
        $o->$method();
    }
}
