#
# SPDX-FileCopyrightText: The LineageOS Project
# SPDX-License-Identifier: Apache-2.0
#

# The configuration (antenna tuning, routing) is realme's, from this phone's extracted vendor files. It stays out of git, and without it
# NFC is left out of the build: NXP's example tuning is for another antenna.
BITRA_NFC_BLOBS := vendor/realme/sm8250-common/proprietary/vendor

ifneq ($(wildcard $(BITRA_NFC_BLOBS)/etc/libnfc-nxp.conf),)
PRODUCT_PACKAGES += \
    android.hardware.nfc-service.nxp \
    init.bitra.nfc.rc \
    Tag

PRODUCT_COPY_FILES += \
    $(BITRA_NFC_BLOBS)/etc/libnfc-nci.conf:$(TARGET_COPY_OUT_VENDOR)/etc/libnfc-nci.conf \
    $(BITRA_NFC_BLOBS)/etc/libnfc-nxp.conf:$(TARGET_COPY_OUT_VENDOR)/etc/libnfc-nxp.conf \
    frameworks/native/data/etc/android.hardware.nfc.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.nfc.xml \
    frameworks/native/data/etc/android.hardware.nfc.hce.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.nfc.hce.xml \
    frameworks/native/data/etc/android.hardware.nfc.hcef.xml:$(TARGET_COPY_OUT_VENDOR)/etc/permissions/android.hardware.nfc.hcef.xml

# Only install a verified image. Flashing also requires HAL patch 0005 with
# ro.vendor.nfc.allow_fw_download=true and driver parameter allow_fw_download=1.
ifeq ($(BITRA_NFC_FIRMWARE),true)
PRODUCT_COPY_FILES += \
    $(BITRA_NFC_BLOBS)/firmware/sn100u.bin:$(TARGET_COPY_OUT_VENDOR)/firmware/sn100u.bin
endif
else
$(warning bitra-mainline: no libnfc-nxp.conf in $(BITRA_NFC_BLOBS), building without NFC)
endif

# Undo the NFC app having disabled itself on earlier builds without the feature
PRODUCT_COPY_FILES += $(LOCAL_DEVICE)/nfc/init.bitra.nfc-enable.rc:$(TARGET_COPY_OUT_SYSTEM_EXT)/etc/init/init.bitra.nfc-enable.rc
