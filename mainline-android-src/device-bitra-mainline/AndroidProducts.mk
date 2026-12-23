#
# SPDX-FileCopyrightText: The LineageOS Project
# SPDX-License-Identifier: Apache-2.0
#

PRODUCT_MAKEFILES := \
    $(LOCAL_DIR)/lineage_bitra_ml.mk

# The release config of this branch is cp2a (vendor/lineage/vars/aosp_target_release).
COMMON_LUNCH_CHOICES := \
    lineage_bitra_ml-cp2a-userdebug \
    lineage_bitra_ml-cp2a-eng
