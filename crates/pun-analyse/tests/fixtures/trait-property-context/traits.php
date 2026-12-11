<?php

namespace TraitContext;

/**
 * @template T
 */
trait Generic
{
    /** @var T */
    public $value;
}

class IntUser
{
    /** @use Generic<int> */
    use Generic;
}

class StringUser extends IntUser
{
    /** @use Generic<string> */
    use Generic;
}

trait Strings
{
    /** @var list<string> */
    public $items;
}

class Ints
{
    /** @var list<int> */
    public $items;
}

class StringsUser extends Ints
{
    use Strings;
}

class Narrow
{
    /** @var list<int> */
    public $items;
}

class Wide extends Narrow
{
    /** @var list<string> */
    public $items;
}

trait PlainItems
{
    /** @var list<int> */
    public array $items = [];
}

class FinalItems
{
    /**
     * @final
     * @var list<int>
     */
    public array $items = [];
}

class FinalItemsUser extends FinalItems
{
    use PlainItems;
}
