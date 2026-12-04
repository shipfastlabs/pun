<?php

declare(strict_types=1);

class UndefinedPropertyOpenParent
{
}

#[\AllowDynamicProperties]
class UndefinedPropertyDynamic
{
}

class UndefinedPropertyOpenGuard extends UndefinedPropertyOpenParent
{
    public ?string $description = null;

    public function load(): void
    {
        $user = $this->user;

        if ($user === null) {
            return;
        }

        $this->description = 'loaded';
    }

    public function loadCoalesced(): void
    {
        $label = $this->user ?? 'none';

        if ($this->user !== null) {
            $this->description = $label;
        }
    }

    public function loadDynamic(UndefinedPropertyDynamic $dynamic): void
    {
        $user = $dynamic->user;

        if ($user === null) {
            return;
        }

        $this->description = 'loaded';
    }
}
