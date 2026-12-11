<?php

namespace PunProtectedPropertyFollowup;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

use function PHPStan\Testing\assertType;

final class Change extends Model
{
}

final class ChangeSet extends Model
{
    /** @return HasMany<Change, $this> */
    public function changes(): HasMany
    {
        return $this->hasMany(Change::class);
    }
}

final class Module extends Model
{
    protected $table = 'pun_modules';
}

class OpenModule extends Model
{
    protected $table = 'pun_modules';
}

final class NotModel
{
    protected string $code = '';

    public function getCodeAttribute(): string
    {
        return $this->code;
    }
}

final class Reads
{
    public function union(ChangeSet|Module $model): void
    {
        $changes = $model->changes;
        $visible = $model->visible;
    }

    public function crate(ChangeSet|\stdClass $value): void
    {
        $changes = $value->changes;
    }

    public function intersection(OpenModule $module): void
    {
        if ($module instanceof \Countable) {
            $visible = $module->visible;
        }
    }

    public function shapes(Module $module): void
    {
        $this->visibleShape($module);
        $this->fillableShape($module);
        $this->code(new NotModel());
    }

    /** @param object{visible: bool} $shape */
    private function visibleShape(object $shape): void
    {
    }

    /** @param object{fillable: array<int, string>} $shape */
    private function fillableShape(object $shape): void
    {
    }

    /** @param object{code: string} $shape */
    private function code(object $shape): void
    {
    }
}

trait Secret
{
    private int $secret = 0;
}

trait Wrapped
{
    use Secret;
}

class SecretModel extends Model
{
    use Secret;
}

final class WrappedModel extends SecretModel
{
    use Wrapped;

    public function getSecretAttribute(): string
    {
        return '';
    }

    public function own(): void
    {
        assertType('int', (new self())->secret);
    }
}

class Holder
{
    use Secret;
}

final class SubHolder extends Holder
{
    public function peek(Holder $holder): void
    {
        $secret = $holder->secret;
    }
}

class Grand
{
    use Secret;
}

class Parented extends Grand
{
    use Secret;

    public function peek(Child $child): void
    {
        $secret = $child->secret;
    }
}

final class Child extends Parented
{
}

trait Items
{
    /** @var list<int> */
    public $items;
}

trait WrappedItems
{
    use Items;
}

class ItemsParent
{
    use Items;
}

class ItemsChild extends ItemsParent
{
    use WrappedItems;
}

final class ItemsGrandChild extends ItemsChild
{
    /** @var list<string> */
    public $items;
}

trait IntItems
{
    /** @var list<int> */
    public $items;
}

class NativeItems
{
    /** @var list<int> */
    public $items;
}

class TraitItems extends NativeItems
{
    use IntItems;
}

final class TraitItemsChild extends TraitItems
{
    /** @var list<string> */
    public $items;
}

abstract class AbstractItems
{
    /** @var list<int> */
    abstract public array $items { get; }
}

trait ArrayItems
{
    /** @var list<int> */
    public array $items = [];
}

class ConcreteItems extends AbstractItems
{
    use ArrayItems;
}

final class ConcreteItemsChild extends ConcreteItems
{
    /** @var list<string> */
    public array $items = [];
}

trait NarrowItems
{
    /** @var list<int> */
    public $items;
}

class WideItems
{
    /** @var list<int|string> */
    public $items;
}

class NarrowedItems extends WideItems
{
    use NarrowItems;
}

final class NarrowedItemsChild extends NarrowedItems
{
    /** @var list<int|string> */
    public $items;
}

trait WideTraitItems
{
    /** @var list<int|string> */
    public $items;
}

class WideTraitUser
{
    use WideTraitItems;
}

class NarrowTraitUser extends WideTraitUser
{
    use NarrowItems;
}

final class NarrowTraitUserChild extends NarrowTraitUser
{
    /** @var list<int|string> */
    public $items;
}

/**
 * @phpstan-type Codes list<int>
 */
trait AliasedItems
{
    /** @var Codes */
    public $items;
}

class AliasedItemsUser
{
    use AliasedItems;
}

final class AliasedItemsChild extends AliasedItemsUser
{
    /** @var list<int> */
    public $items;
}

trait SelfItems
{
    /** @var self */
    public $item;
}

trait GrandItems
{
    /** @var SelfItemsUser */
    public $item;
}

class SelfItemsUser
{
    use SelfItems;
}

class GrandItemsUser extends SelfItemsUser
{
    use GrandItems;
}

final class GrandItemsChild extends GrandItemsUser
{
    /** @var SelfItemsUser */
    public $item;
}

/**
 * @template T
 */
trait GenericItems
{
    /** @var T */
    public $value;
}

class GenericItemsUser
{
    /** @use GenericItems<int> */
    use GenericItems;
}

class GenericItemsMiddle extends GenericItemsUser
{
    /** @use GenericItems<string> */
    use GenericItems;
}

final class GenericItemsChild extends GenericItemsMiddle
{
    /** @var int */
    public $value;
}

/**
 * @template T of int|string
 */
trait InnerHandlers
{
    /** @var callable(T): void */
    public $handler;
}

trait OuterHandlers
{
    /** @use InnerHandlers<string> */
    use InnerHandlers;
}

class HandlersUser
{
    use OuterHandlers;
}

final class HandlersChild extends HandlersUser
{
    /** @var callable(string): void */
    public $handler;
}
