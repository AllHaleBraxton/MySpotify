//! Building blocks that know nothing about music.

mod choices;
pub mod dates;
mod fetch;
mod hint;
mod icons;
mod images;
mod loading;
mod modal;
mod observe;
mod select;
pub mod storage;
mod text;

pub use self::{
    choices::{Checkbox, RadioButton},
    fetch::{Fetched, Loaded, fetched, fetched_unless},
    hint::{Hint, InfoHint},
    icons::{Icon, IconSize, Svg},
    images::{IdealImage, best_image, first_image},
    loading::{LoadingButton, Skeleton, Spinner, SpinnerBlock, TextSkeleton},
    modal::{Align, Dialog, Modal, Place, Popover},
    observe::{is_near, size_of},
    select::Select,
    text::copy,
};
